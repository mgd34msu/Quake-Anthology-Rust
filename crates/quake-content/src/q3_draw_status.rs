// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 draw status kernels. Pure core of
//! `src/content/q3/presentation/draw-status.ts` (cg_draw.c): center-print
//! layout, lagometer rings, and disconnect blinking.

pub const LAG_SAMPLES: usize = 128;
pub const MAX_LAGOMETER_PING: i32 = 900;
pub const MAX_LAGOMETER_RANGE: i32 = 300;
pub const CENTER_LINE_MAX: usize = 50;
pub const CENTER_LINE_HEIGHT: f64 = 16.0;
pub const CENTER_LINE_FACTOR: f64 = 1.5;
pub const LAGOMETER_Y_BASE: i32 = 432;
pub const LAGOMETER_Y_MISSIONPACK: i32 = 336;
pub const DISCONNECT_Y: i32 = 100;
pub const DISCONNECT_ICON: i32 = 48;
pub const CMD_BACKUP: i32 = 64;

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

/// Center-print line truncated to 50 chars.
pub fn truncate_line(line: &str) -> &str {
    if line.len() > CENTER_LINE_MAX {
        &line[..CENTER_LINE_MAX]
    } else {
        line
    }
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

/// `ClientDrawStatusHost` seam.
pub trait DrawStatusHost {
    fn centertime_numeric(&self) -> f64;
    fn lagometer_int(&self) -> i32;
    fn local_server(&self) -> i32;
    fn command_number(&self) -> i32;
    fn command_time(&self, number: i32) -> Option<i32>;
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
    pub fn center_print(&mut self, text: &str, y: i32, char_width: i32) {
        self.center_print = text.to_string();
        self.center_time = self.time;
        self.center_y = y;
        self.center_char_width = char_width;
        self.center_lines = 1 + text.matches('\n').count() as i32;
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
    pub fn center_fade<H: DrawStatusHost>(&self, host: &H) -> Option<f64> {
        let duration = f(1000.0 * host.centertime_numeric());
        let elapsed = self.time.wrapping_sub(self.center_time);
        if self.center_time == 0 || (elapsed as f64) >= duration {
            return None;
        }
        let remaining = duration - elapsed as f64;
        Some(if remaining < 200.0 {
            remaining / 200.0
        } else {
            1.0
        })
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
    pub fn disconnect_draws<H: DrawStatusHost>(&self, host: &H, command_time: i32) -> Result<bool, String> {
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

#[cfg(test)]
mod q3_draw_status_tests {
    use super::*;

    #[test]
    fn layout() {
        assert_eq!(LAG_SAMPLES, 128);
        assert_eq!(MAX_LAGOMETER_PING, 900);
        assert_eq!(MAX_LAGOMETER_RANGE, 300);
        assert_eq!(center_start_y(200, 3), 176);
        assert_eq!(center_start_y(200, 1), 192);
        assert_eq!(line_height(8), 12);
        assert_eq!(line_height(16), 24);
        assert_eq!(truncate_line(&"x".repeat(60)).len(), 50);
        assert_eq!(truncate_line("short"), "short");
        assert_eq!(lagometer_y(false), 432);
        assert_eq!(lagometer_y(true), 336);
    }

    #[test]
    fn lagometer() {
        assert_eq!(sample_index(5, 0), 4);
        assert_eq!(sample_index(5, 4), 0);
        assert_eq!(sample_index(0, 0), 127);
        assert_eq!(frame_sample(1000, 900), 100);
        assert!((frame_scale(48.0) - f(f(16.0) / 300.0)).abs() < 1e-9);
        assert!((ping_scale(48.0) - f(f(24.0) / 900.0)).abs() < 1e-9);
        assert!(disconnect_visible(0));
        assert!(!disconnect_visible(512));
        assert!(disconnect_visible(1024));
        assert_eq!(disconnect_command(100), 37);
        assert_eq!(lag_color(5.0, 0), 3);
        assert_eq!(lag_color(5.0, 1), 5);
        assert_eq!(lag_color(-5.0, 1), 4);
        assert_eq!(lag_color(-5.0, 0), 2);
        assert_eq!(CMD_BACKUP, 64);
    }
}
