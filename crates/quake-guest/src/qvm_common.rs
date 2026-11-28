// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM common syscall model.
//! Port of the model in
//! `src/compat/qvm/common-syscalls.ts` (`QvmCalendar`,
//! console-command timing): calendar record writing, `CG_ARGS`
//! buffer bound, and command `exec_when` kinds. Trap dispatch
//! stays host-bound.

/// `QvmCalendar` in `src/compat/qvm/common-syscalls.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QvmCalendar {
    pub second: i32,
    pub minute: i32,
    pub hour: i32,
    pub day: i32,
    pub month: i32,
    pub year: i32,
    pub weekday: i32,
    pub year_day: i32,
    pub is_dst: i32,
}

impl QvmCalendar {
    pub fn words(&self) -> [i32; 9] {
        [
            self.second,
            self.minute,
            self.hour,
            self.day,
            self.month,
            self.year,
            self.weekday,
            self.year_day,
            self.is_dst,
        ]
    }
}

/// `CG_ARGS` buffer: `Cmd_Args` exceeds its source buffer at 1024.
pub const ARGS_MAX: usize = 1024;

/// Console-command exec timing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecWhen {
    Now,
    Insert,
    Append,
}

/// `CG_ARGS` text writing: error when the joined args reach the
/// 1024-byte bound.
pub fn check_args(text: &str) -> Result<(), String> {
    if text.len() >= ARGS_MAX {
        return Err("Cmd_Args exceeds its source buffer".to_string());
    }
    Ok(())
}

/// Command text join (after the first argv word).
pub fn command_args(argv: &[String]) -> String {
    argv.iter().skip(1).cloned().collect::<Vec<_>>().join(" ")
}
