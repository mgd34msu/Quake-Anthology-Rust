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
