// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 misc + shader remap kernels. Pure core of
//! `src/content/q3/base/game/misc.ts` and `shader-remaps.ts`: teleport
//! terms, portal frames, roll packing, remap limits and folding.

pub const MOD_TELEFRAG: i32 = 18;
pub const EF_TELEPORT_BIT: i32 = 4;
pub const TELEPORT_VELOCITY: f64 = 400.0;
pub const TELEPORT_PM_TIME: i32 = 160;
pub const TELEPORT_Z_UP: f64 = 1.0;
pub const KILLBOX_CANDIDATES: usize = 1024;
pub const KILLBOX_DAMAGE: i32 = 100000;
pub const PORTAL_FRAME_ONE: i32 = 25;
pub const PORTAL_FRAME_TWO: i32 = 75;
pub const PORTAL_THINK: i32 = 100;
pub const MAX_QPATH: usize = 64;
pub const MAX_SHADER_REMAPS: usize = 128;
pub const ENTRY_BUFFER_BYTES: usize = 133;
pub const STATE_BUFFER_BYTES: usize = 4096;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Portal camera packed roll: (roll / 360) * 256, int32.
pub fn packed_roll(roll: f64) -> i32 {
    let packed = f(f(f(roll) / 360.0) * 256.0);
    if (-2147483648.0..2147483648.0).contains(&packed) {
        packed as i32
    } else {
        -2147483648
    }
}

/// Portal surface frame from spawnflags bits 0/1.
pub fn portal_frame(spawnflags: i32) -> i32 {
    if (spawnflags & 1) != 0 {
        PORTAL_FRAME_ONE
    } else if (spawnflags & 2) != 0 {
        PORTAL_FRAME_TWO
    } else {
        0
    }
}

/// Portal surface powerups gate: bit 2 clears.
pub fn portal_powerups(spawnflags: i32) -> i32 {
    if (spawnflags & 4) != 0 {
        0
    } else {
        1
    }
}

/// Portal surface think time.
pub fn portal_think_time(time: i32) -> i32 {
    time.wrapping_add(PORTAL_THINK)
}

/// Quake path truncation: cut at NUL, byte-valued units, cap 63.
pub fn quake_path(value: &str) -> Option<String> {
    let nul = value.find('\0').unwrap_or(value.len());
    let path = &value[..nul];
    if path.chars().any(|c| (c as u32) > 255) {
        return None;
    }
    Some(path.chars().take(MAX_QPATH - 1).collect())
}

/// ASCII fold for path compare: lowercase a-z to A-Z.
pub fn fold_ascii_byte(value: u32) -> u32 {
    if (97..=122).contains(&value) {
        value - 32
    } else {
        value
    }
}

/// Case-insensitive qpath equality with length gate.
pub fn qpath_equal(left: &str, right: &str) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.chars()
        .zip(right.chars())
        .all(|(a, b)| fold_ascii_byte(a as u32) == fold_ascii_byte(b as u32))
}

/// Stored time offset: finite int32-magnitude, float32-rounded.
pub fn stored_time_offset(value: f64) -> Option<f64> {
    let stored = f(value);
    if !stored.is_finite() || stored.abs() > 2_147_483_647.0 {
        None
    } else {
        Some(stored)
    }
}
