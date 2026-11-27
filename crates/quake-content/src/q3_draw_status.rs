// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 draw status kernels. Pure core of
//! `src/content/q3/presentation/draw-status.ts` (cg_draw.c): center-print
//! layout, lagometer rings, and disconnect blinking.

use crate::q3_draw_tools::{draw_strlen, fade_color};
use quake_core::q3_font_draw::{text_height, text_width, FontSet};

pub const LAG_SAMPLES: usize = 128;
pub const MAX_LAGOMETER_PING: i32 = 900;
pub const MAX_LAGOMETER_RANGE: i32 = 300;
pub const CENTER_LINE_MAX: usize = 50;
pub const CENTER_SOURCE_MAX: usize = 1023;
pub const CENTER_LINE_HEIGHT: f64 = 16.0;
pub const CENTER_LINE_FACTOR: f64 = 1.5;
pub const LAGOMETER_Y_BASE: i32 = 432;
pub const LAGOMETER_Y_MISSIONPACK: i32 = 336;
pub const DISCONNECT_Y: i32 = 100;
pub const DISCONNECT_ICON: i32 = 48;
pub const CMD_BACKUP: i32 = 64;
pub const LAG_YELLOW: [f64; 4] = [1.0, 1.0, 0.0, 1.0];
pub const LAG_BLUE: [f64; 4] = [0.0, 0.0, 1.0, 1.0];
pub const LAG_GREEN: [f64; 4] = [0.0, 1.0, 0.0, 1.0];
pub const LAG_RED: [f64; 4] = [1.0, 0.0, 0.0, 1.0];

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Center-print initial Y: centered line block of 16px rows.
pub fn center_start_y(center_y: i32, lines: i32) -> i32 {
    center_y - (lines * 16) / 2
}

/// Center-print line height: char width times 1.5.
pub fn line_height(char_width: i32) -> i32 {
    f(f(char_width as f64) * f(CENTER_LINE_FACTOR)) as i32
}

/// `sourceText` — NUL-terminated source-byte string, capped at 1023 chars.
pub fn center_source_text(text: &str) -> Result<String, String> {
    let value = text.split('\0').next().unwrap_or("");
    for ch in value.chars() {
        if ch as u32 > 255 {
            return Err("Center print requires source byte characters".to_string());
        }
    }
    Ok(value.chars().take(CENTER_SOURCE_MAX).collect())
}

/// Center-print line truncated to 50 chars.
pub fn truncate_line(line: &str) -> &str {
    for (count, (index, _)) in line.char_indices().enumerate() {
        if count == CENTER_LINE_MAX {
            return &line[..index];
        }
    }
    line
}

/// Lagometer Y by product.
pub fn lagometer_y(missionpack: bool) -> i32 {
    if missionpack {
        LAGOMETER_Y_MISSIONPACK
    } else {
        LAGOMETER_Y_BASE
    }
}

/// Lagometer sample index for column a: newest backwards.
pub fn sample_index(count: i32, column: i32) -> usize {
    ((count - 1 - column) as usize) & (LAG_SAMPLES - 1)
}

/// Frame sample value: time minus the latest snapshot time.
pub fn frame_sample(time: i32, latest_snapshot_time: i32) -> i32 {
    time.wrapping_sub(latest_snapshot_time)
}

/// Lagometer scale for frame samples: (height/3) / 300.
pub fn frame_scale(adjusted_height: f64) -> f64 {
    f(f(adjusted_height / 3.0) / MAX_LAGOMETER_RANGE as f64)
}

/// Lagometer scale for snapshot pings: (height/2) / 900.
pub fn ping_scale(adjusted_height: f64) -> f64 {
    f(f(adjusted_height / 2.0) / MAX_LAGOMETER_PING as f64)
}

/// Disconnect icon blink: drawn on even 512ms phases.
pub fn disconnect_visible(time: i32) -> bool {
    ((time >> 9) & 1) == 0
}

/// Disconnect command number: current minus CMD_BACKUP plus 1.
pub fn disconnect_command(current_number: i32) -> i32 {
    current_number.wrapping_sub(CMD_BACKUP).wrapping_add(1)
}

/// Lagometer color indices: 1 yellow, 2 blue, 3 green, 4 red, 5 yellow-flag.
pub fn lag_color(frame_value: f64, snapshot_flag: i32) -> i32 {
    if frame_value > 0.0 {
        if (snapshot_flag & 1) != 0 {
            5
        } else {
            3
        }
    } else if frame_value < 0.0 {
        if (snapshot_flag & 1) != 0 {
            4
        } else {
            2
        }
    } else {
        1
    }
}

// --- Live layer: ClientDrawStatus ---
// Port of `ClientDrawStatus` in `src/content/q3/presentation/draw-status.ts`:
// center-print state, lagometer ring buffers, disconnect/lagometer gates.
// The host-loop dispatch (`drawCenterString`, `drawDisconnect`,
// `drawLagometer`) renders through the `DrawStatusHost` draw seam;
// renderer output stays host remainder, never faked here.

/// `ClientDrawStatusHost` seam. Reads are `readVmCvar`/`commands`
/// (`cg_centertime`, `cg_lagometer`, `cg_nopredict`,
/// `g_synchronousClients`, `staticState.localServer`, `CommandSource`);
/// draws are `ClientDrawTools`/`Draw2D` plus the media shader seam.
pub trait DrawStatusHost {
    fn centertime_numeric(&self) -> f64;
    fn lagometer_int(&self) -> i32;
    fn local_server(&self) -> i32;
    fn command_number(&self) -> i32;
    fn command_time(&self, number: i32) -> Option<i32>;
    /// `cg_nopredict` integer.
    fn nopredict_int(&self) -> i32;
    /// `g_synchronousClients` integer.
    fn synchronous_clients_int(&self) -> i32;
    /// `Draw2D.setColor` — `None` clears (TS `setColor(null)`).
    fn set_color(&mut self, color: Option<[f64; 4]>);
    /// `ClientDrawTools.drawPic` over a named shader; `None` is TS `null`.
    fn draw_pic(&mut self, rect: [i32; 4], shader: Option<&str>);
    /// `ClientDrawTools.drawBigString` — 16x16 shadowed text.
    fn draw_big_string(&mut self, x: i32, y: i32, text: &str);
    /// `ClientDrawTools.drawStringExt` — fixed-char text; shadowed,
    /// no forced color (TS center-print baseq3 options).
    fn draw_string_ext(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        color: [f64; 4],
        char_width: i32,
        char_height: i32,
    );
    /// `textPaint` — missionpack proportional text (scale 0.5).
    fn text_paint(&mut self, x: i32, y: i32, scale: f32, color: [f64; 4], text: &str, style: i32);
    /// `Draw2D.adjust` (stretch-640 to device rect).
    fn adjust_from_640(&self, rect: [i32; 4]) -> [i32; 4];
    /// `Draw2D.stretchPixels` with the white picture.
    fn stretch_pixels(&mut self, rect: [i32; 4]);
    /// `media.resources.registerShader` — async in TS, sync here.
    fn register_shader(&mut self, name: &str) -> Option<String>;
}

/// Center-print line with its draw position.
#[derive(Clone, Debug, PartialEq)]
pub struct CenterLine {
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub height: i32,
}

/// `ClientDrawStatus` live state machine.
#[derive(Debug, Clone)]
pub struct ClientDrawStatus {
    pub missionpack: bool,
    pub center_print: String,
    pub center_time: i32,
    pub center_y: i32,
    pub center_char_width: i32,
    pub center_lines: i32,
    pub frame_samples: [i32; LAG_SAMPLES],
    pub snapshot_flags: [i32; LAG_SAMPLES],
    pub snapshot_samples: [i32; LAG_SAMPLES],
    pub frame_count: i32,
    pub snapshot_count: i32,
    pub time: i32,
    pub latest_snapshot_time: i32,
}

impl ClientDrawStatus {
    pub fn new(missionpack: bool) -> Self {
        Self {
            missionpack,
            center_print: String::new(),
            center_time: 0,
            center_y: 0,
            center_char_width: 0,
            center_lines: 1,
            frame_samples: [0; LAG_SAMPLES],
            snapshot_flags: [0; LAG_SAMPLES],
            snapshot_samples: [0; LAG_SAMPLES],
            frame_count: 0,
            snapshot_count: 0,
            time: 0,
            latest_snapshot_time: 0,
        }
    }

    /// `centerPrint` — stores source text and counts newlines.
    pub fn center_print(&mut self, text: &str, y: i32, char_width: i32) -> Result<(), String> {
        self.center_print = center_source_text(text)?;
        self.center_time = self.time;
        self.center_y = y;
        self.center_char_width = char_width;
        self.center_lines = 1 + self.center_print.matches('\n').count() as i32;
        Ok(())
    }

    /// `drawCenterString` line split — 50-char lines, centered.
    pub fn center_lines(&self) -> Vec<CenterLine> {
        if self.center_time == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut y = center_start_y(self.center_y, self.center_lines);
        let height = line_height(self.center_char_width);
        for raw in self.center_print.split('\n') {
            let line = truncate_line(raw);
            let width = self.center_char_width * visible_len(line) as i32;
            out.push(CenterLine {
                text: line.to_string(),
                x: 320 - width / 2,
                y,
                height,
            });
            y += height;
        }
        out
    }

    /// Fade alpha for the current center print, if still visible.
    /// Delegates to `q3_draw_tools::fade_color` (TS `fadeColor`).
    pub fn center_fade<H: DrawStatusHost>(&self, host: &H) -> Option<f64> {
        let duration = f(1000.0 * f(host.centertime_numeric()));
        fade_color(self.time as f64, self.center_time as f64, duration).map(|color| color.w as f64)
    }

    /// `addLagometerFrameInfo`.
    pub fn add_frame_info(&mut self) {
        let slot = (self.frame_count as usize) & (LAG_SAMPLES - 1);
        self.frame_samples[slot] = frame_sample(self.time, self.latest_snapshot_time);
        self.frame_count = self.frame_count.wrapping_add(1);
    }

    /// `addLagometerSnapshotInfo` — null samples read -1.
    pub fn add_snapshot_info(&mut self, sample: Option<(i32, i32)>) {
        let slot = (self.snapshot_count as usize) & (LAG_SAMPLES - 1);
        match sample {
            None => self.snapshot_samples[slot] = -1,
            Some((ping, flags)) => {
                self.snapshot_samples[slot] = ping;
                self.snapshot_flags[slot] = flags;
            }
        }
        self.snapshot_count = self.snapshot_count.wrapping_add(1);
    }

    /// Lagometer Y by product.
    pub fn lagometer_y(&self) -> i32 {
        lagometer_y(self.missionpack)
    }

    /// `drawDisconnect` gate — draws unless the command is newer.
    pub fn disconnect_draws<H: DrawStatusHost>(
        &self,
        host: &H,
        command_time: i32,
    ) -> Result<bool, String> {
        let current = disconnect_command(host.command_number());
        let time = match host.command_time(current) {
            Some(t) => t,
            None => return Err("CG_DrawDisconnect command fell outside CMD_BACKUP".to_string()),
        };
        if time <= command_time || time > self.time {
            return Ok(false);
        }
        Ok(true)
    }

    /// Lagometer visibility — off while a local server runs.
    pub fn lagometer_shows<H: DrawStatusHost>(&self, host: &H) -> bool {
        host.lagometer_int() != 0 && host.local_server() == 0
    }

    /// Column color for sample `column`.
    pub fn column_color(&self, column: i32) -> i32 {
        let slot = sample_index(self.frame_count, column);
        let value = self.frame_samples[slot] as f64;
        let flags = self.snapshot_flags[slot];
        lag_color(value, flags)
    }

    /// `drawCenterString` — host-loop dispatch over the seams.
    /// `fonts` is required for missionpack (`textWidth`/`textHeight`
    /// plus `textPaint`); the renderer itself stays host remainder.
    pub fn draw_center_string<H: DrawStatusHost>(
        &self,
        host: &mut H,
        fonts: Option<&FontSet>,
    ) -> Result<(), String> {
        if self.center_time == 0 {
            return Ok(());
        }
        let alpha = match self.center_fade(host) {
            Some(alpha) => alpha,
            None => return Ok(()),
        };
        let color = [1.0, 1.0, 1.0, alpha];
        let mut y = center_start_y(self.center_y, self.center_lines);
        if self.missionpack {
            let fonts = match fonts {
                Some(fonts) if fonts.profile == "cgame" => fonts,
                _ => return Err("Missionpack center print requires cgame fonts".to_string()),
            };
            for raw in self.center_print.split('\n') {
                let line = truncate_line(raw);
                let _ = draw_strlen(line)?;
                let width = text_width(fonts, line, 0.5, 0);
                let height = text_height(fonts, line, 0.5, 0);
                let x = (640 - width) / 2;
                host.text_paint(x, y + height, 0.5, color, line, 6);
                y += height + 6;
            }
        } else {
            let height = line_height(self.center_char_width);
            for raw in self.center_print.split('\n') {
                let line = truncate_line(raw);
                let width = self.center_char_width * (draw_strlen(line)? as i32);
                let x = (640 - width) / 2;
                host.draw_string_ext(x, y, line, color, self.center_char_width, height);
                y += height;
            }
        }
        host.set_color(None);
        Ok(())
    }

    /// `drawDisconnect` — host-loop dispatch over the seams.
    /// `snapshot_command_time` is `state.snap.playerState.commandTime`
    /// (`None` is TS `state.snap === null`). The text/icon pixels and
    /// the `gfx/2d/net.tga` registration stay host remainder.
    pub fn draw_disconnect<H: DrawStatusHost>(
        &self,
        host: &mut H,
        snapshot_command_time: Option<i32>,
    ) -> Result<(), String> {
        let snapshot_time = match snapshot_command_time {
            Some(value) => value,
            None => return Err("CG_DrawDisconnect requires a current snapshot".to_string()),
        };
        let number = disconnect_command(host.command_number());
        let command_time = match host.command_time(number) {
            Some(value) => value,
            None => return Err("CG_DrawDisconnect command fell outside CMD_BACKUP".to_string()),
        };
        if command_time <= snapshot_time || command_time > self.time {
            return Ok(());
        }
        let message = "Connection Interrupted";
        let width = (draw_strlen(message)? as i32) * 16;
        host.draw_big_string((640 - width) / 2, DISCONNECT_Y, message);
        if !disconnect_visible(self.time) {
            return Ok(());
        }
        let shader = host.register_shader("gfx/2d/net.tga");
        host.draw_pic(
            [
                640 - DISCONNECT_ICON,
                480 - DISCONNECT_ICON,
                DISCONNECT_ICON,
                DISCONNECT_ICON,
            ],
            shader.as_deref(),
        );
        Ok(())
    }

    /// `drawLagometer` — host-loop dispatch over the seams.
    /// When hidden this is a pure `drawDisconnect` call. The column
    /// pixels, shader pictures, `snc` text and icon stay host
    /// remainder behind the `DrawStatusHost` draw seam.
    pub fn draw_lagometer<H: DrawStatusHost>(
        &self,
        host: &mut H,
        snapshot_command_time: Option<i32>,
    ) -> Result<(), String> {
        if !self.lagometer_shows(host) {
            return self.draw_disconnect(host, snapshot_command_time);
        }
        let x = 640 - DISCONNECT_ICON;
        let y = self.lagometer_y();
        let rect = [x, y, DISCONNECT_ICON, DISCONNECT_ICON];
        host.set_color(None);
        host.draw_pic(rect, Some("lagometer"));
        let adjusted = host.adjust_from_640(rect);
        let adjusted_width = adjusted[2];
        let adjusted_height = adjusted[3] as f64;
        let base_x = adjusted[0] + adjusted[2];
        let mut color: i32 = -1;
        let frame_range = f(adjusted_height / 3.0);
        let mid = f(adjusted[1] as f64 + frame_range);
        let fscale = frame_scale(adjusted_height);
        for column in 0..adjusted_width {
            let slot = sample_index(self.frame_count, column);
            let mut value = f(self.frame_samples[slot] as f64);
            value = f(value * fscale);
            let px = base_x - column;
            if value > 0.0 {
                if color != 1 {
                    color = 1;
                    host.set_color(Some(LAG_YELLOW));
                }
                if value > frame_range {
                    value = frame_range;
                }
                host.stretch_pixels([px, f(mid - value) as i32, 1, value as i32]);
            } else if value < 0.0 {
                if color != 2 {
                    color = 2;
                    host.set_color(Some(LAG_BLUE));
                }
                value = f(-value);
                if value > frame_range {
                    value = frame_range;
                }
                host.stretch_pixels([px, mid as i32, 1, value as i32]);
            }
        }
        let snap_range = f(adjusted_height / 2.0);
        let pscale = ping_scale(adjusted_height);
        let bottom = f(adjusted[1] as f64 + adjusted[3] as f64);
        for column in 0..adjusted_width {
            let slot = sample_index(self.snapshot_count, column);
            let raw = f(self.snapshot_samples[slot] as f64);
            let px = base_x - column;
            if raw > 0.0 {
                if (self.snapshot_flags[slot] & 1) != 0 {
                    if color != 5 {
                        color = 5;
                        host.set_color(Some(LAG_YELLOW));
                    }
                } else if color != 3 {
                    color = 3;
                    host.set_color(Some(LAG_GREEN));
                }
                let mut value = f(raw * pscale);
                if value > snap_range {
                    value = snap_range;
                }
                host.stretch_pixels([px, f(bottom - value) as i32, 1, value as i32]);
            } else if raw < 0.0 {
                if color != 4 {
                    color = 4;
                    host.set_color(Some(LAG_RED));
                }
                host.stretch_pixels([px, f(bottom - snap_range) as i32, 1, snap_range as i32]);
            }
        }
        host.set_color(None);
        if host.nopredict_int() != 0 || host.synchronous_clients_int() != 0 {
            host.draw_big_string(adjusted[0], adjusted[1], "snc");
        }
        self.draw_disconnect(host, snapshot_command_time)
    }
}

fn visible_len(text: &str) -> usize {
    let mut count = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '^' {
            if let Some(next) = chars.peek() {
                if next.len_utf8() == 1 && *next as u32 != 0 && *next != '^' {
                    let _ = chars.next();
                    continue;
                }
            }
        }
        count += 1;
    }
    count
}
