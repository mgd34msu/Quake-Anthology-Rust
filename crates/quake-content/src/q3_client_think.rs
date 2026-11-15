// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client think kernels. Pure core of
//! `src/content/q3/team-arena/client-think.ts` (g_active.c): trace masks,
//! command timing, pmove clamps, and intermission zeroes.

pub const MASK_PLAYERSOLID: i32 = 1 | 0x10000 | 0x200_0000;
pub const CONTENTS_BODY: i32 = 0x200_0000;
pub const CONTENTS_BOTCLIP: i32 = 0x400_000;
pub const CONTENTS_TRIGGER: i32 = 0x4000_0000;
pub const EF_FIRING: i32 = 0x100;
pub const REWARD_FLAGS: i32 = 0x8 | 0x40 | 0x800 | 0x8000 | 0x10000 | 0x20000;
pub const TRIGGER_RANGE: [f64; 3] = [40.0, 40.0, 52.0];
pub const CMD_AHEAD: i32 = 200;
pub const CMD_BEHIND: i32 = 1000;
pub const MSEC_CAP: i32 = 200;
pub const PMOVE_MIN: i32 = 8;
pub const PMOVE_MAX: i32 = 33;
pub const SP_ZERO_AFTER: i32 = 1000;
pub const SP_CENTER_START: i32 = 2000;
pub const SP_CENTER_END: i32 = 2500;
pub const INVULN_HALF: f64 = 42.0;
pub const PM_NORMAL: i32 = 0;
pub const PM_NOCLIP: i32 = 1;
pub const PM_DEAD: i32 = 3;
pub const PM_SPINTERMISSION: i32 = 6;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Clamp a command server time into [time - 1000, time + 200].
pub fn clamp_command_time(server_time: i32, time: i32) -> i32 {
    let mut value = server_time;
    if value > time.wrapping_add(CMD_AHEAD) {
        value = time.wrapping_add(CMD_AHEAD);
    }
    if value < time.wrapping_sub(CMD_BEHIND) {
        value = time.wrapping_sub(CMD_BEHIND);
    }
    value
}

/// Command msec, capped at 200 when positive.
pub fn command_msec(server_time: i32, command_time: i32) -> i32 {
    let msec = server_time.wrapping_sub(command_time);
    if msec > MSEC_CAP {
        MSEC_CAP
    } else {
        msec
    }
}

/// Pmove msec clamp into [8, 33].
pub fn clamp_pmove(msec: i32) -> i32 {
    msec.clamp(PMOVE_MIN, PMOVE_MAX)
}

/// Fixed-pmove rounding: ceil server time to whole pmove steps.
pub fn fixed_command_time(server_time: i32, pmove_msec: i32) -> i32 {
    let steps = server_time.wrapping_add(pmove_msec - 1) / pmove_msec;
    steps * pmove_msec
}

/// Trace mask for the thinking client.
pub fn trace_mask(dead: bool, bot: bool) -> i32 {
    if dead {
        MASK_PLAYERSOLID & !CONTENTS_BODY
    } else if bot {
        MASK_PLAYERSOLID | CONTENTS_BOTCLIP
    } else {
        MASK_PLAYERSOLID
    }
}

/// Single-player intermission zeroing window: nonzero past 1000 ms.
pub fn sp_zeroes(elapsed: i32) -> bool {
    elapsed >= SP_ZERO_AFTER
}

/// Single-player centerview window [2000, 2500] ms.
pub fn sp_centerview(elapsed: i32) -> bool {
    (SP_CENTER_START..=SP_CENTER_END).contains(&elapsed)
}

/// Force-respawn due after the configured seconds.
pub fn force_respawn_due(elapsed: i32, seconds: i32) -> bool {
    seconds > 0 && elapsed > seconds * 1000
}

#[cfg(test)]
mod q3_client_think_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MASK_PLAYERSOLID, 1 | 0x10000 | 0x2000000);
        assert_eq!(CONTENTS_BOTCLIP, 0x400000);
        assert_eq!(CONTENTS_TRIGGER, 0x40000000);
        assert_eq!(EF_FIRING, 0x100);
        assert_eq!(
            REWARD_FLAGS,
            0x8 | 0x40 | 0x800 | 0x8000 | 0x10000 | 0x20000
        );
        assert_eq!(TRIGGER_RANGE, [40.0, 40.0, 52.0]);
        assert_eq!(INVULN_HALF, 42.0);
        assert_eq!(PM_SPINTERMISSION, 6);
        assert_eq!(trace_mask(true, false), MASK_PLAYERSOLID & !CONTENTS_BODY);
        assert_eq!(trace_mask(false, true), MASK_PLAYERSOLID | CONTENTS_BOTCLIP);
        assert_eq!(trace_mask(false, false), MASK_PLAYERSOLID);
    }

    #[test]
    fn timing() {
        assert_eq!(clamp_command_time(10000, 1000), 1200);
        assert_eq!(clamp_command_time(-5000, 1000), 0);
        assert_eq!(clamp_command_time(1050, 1000), 1050);
        assert_eq!(command_msec(500, 100), 200);
        assert_eq!(command_msec(250, 100), 150);
        assert_eq!(clamp_pmove(4), 8);
        assert_eq!(clamp_pmove(40), 33);
        assert_eq!(clamp_pmove(16), 16);
        assert_eq!(fixed_command_time(100, 16), 112);
        assert_eq!(fixed_command_time(96, 16), 96);
        assert!(!sp_zeroes(999));
        assert!(sp_zeroes(1000));
        assert!(sp_centerview(2000));
        assert!(sp_centerview(2500));
        assert!(!sp_centerview(2501));
        assert!(force_respawn_due(10001, 10));
        assert!(!force_respawn_due(10000, 10));
        assert!(!force_respawn_due(100000, 0));
    }
}
