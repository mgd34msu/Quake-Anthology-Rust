// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 batch move codec.
//! Port of `src/network/q2/codecs/clc_batch_move.ts` and
//! `src/network/q2/codecs/kex-usercmd.ts`: bit reader/writer
//! limits, angle-component deltas, and the KEX usercmd bits.

/// Maximum batched frames.
pub const MAX_CLC_BATCH_MOVE_FRAMES: usize = 4;

/// Maximum batched commands.
pub const MAX_CLC_BATCH_MOVE_CMDS: usize = 32;

/// `CLC_Q2PRO_MOVE_NODELTA`.
pub const CLC_Q2PRO_MOVE_NODELTA: u8 = 10;

/// `CLC_Q2PRO_MOVE_BATCHED`.
pub const CLC_Q2PRO_MOVE_BATCHED: u8 = 11;

/// KEX usercmd delta bits.
pub const KEX_ANGLE_BITS: [u8; 3] = [1, 2, 4];
pub const KEX_FORWARD_BIT: u8 = 8;
pub const KEX_SIDE_BIT: u8 = 16;
pub const KEX_BUTTONS_BIT: u8 = 64;
pub const KEX_SERVER_FRAME_BIT: u8 = 128;

/// `readBatchMoveAngleComponent`: delta-flagged angle decoding.
pub fn batch_move_angle(prev_angle: i32, delta_flag: bool, delta_or_absolute: i32) -> i32 {
    if delta_flag {
        prev_angle + delta_or_absolute
    } else {
        delta_or_absolute
    }
}

/// `seedFromPrev`: inherit the previous command's fields.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UsercmdSeed {
    pub angles: [i32; 3],
    pub forward_move: f32,
    pub side_move: f32,
    pub up_move: f32,
    pub buttons: i32,
    pub impulse: i32,
    pub msec: i32,
}

impl UsercmdSeed {
    pub fn empty() -> Self {
        Self {
            angles: [0; 3],
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0,
            impulse: 0,
            msec: 0,
        }
    }
}

/// BitWriter byte-count accounting: unflushed bits.
pub fn bit_writer_bytes(bits_written: usize) -> usize {
    bits_written / 8
}

/// KEX usercmd bits for a change set.
pub fn kex_usercmd_bits(
    angles_changed: [bool; 3],
    forward_changed: bool,
    side_changed: bool,
    buttons_changed: bool,
    server_frame_changed: bool,
) -> u8 {
    let mut bits: u8 = 0;
    for (axis, changed) in angles_changed.iter().enumerate() {
        if *changed {
            bits |= KEX_ANGLE_BITS[axis];
        }
    }
    if forward_changed {
        bits |= KEX_FORWARD_BIT;
    }
    if side_changed {
        bits |= KEX_SIDE_BIT;
    }
    if buttons_changed {
        bits |= KEX_BUTTONS_BIT;
    }
    if server_frame_changed {
        bits |= KEX_SERVER_FRAME_BIT;
    }
    bits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_move() {
        assert_eq!(MAX_CLC_BATCH_MOVE_FRAMES, 4);
        assert_eq!(MAX_CLC_BATCH_MOVE_CMDS, 32);
        assert_eq!(batch_move_angle(100, true, -5), 95);
        assert_eq!(batch_move_angle(100, false, 200), 200);
        assert_eq!(bit_writer_bytes(5), 0);
        assert_eq!(bit_writer_bytes(13), 1);
        assert_eq!(kex_usercmd_bits([true, false, true], true, false, true, false), 0b01001101);
        assert_eq!(UsercmdSeed::empty().buttons, 0);
    }
}
