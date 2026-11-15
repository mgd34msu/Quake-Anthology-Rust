// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM natives (trap table).
//! Port of `src/guest/qvm/` native surface (trap numbers).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum QvmNative {
    Index = 0,
    Fprintf = 1,
    ConsolePrint = 2,
    Error = 3,
    Syscall = 4,
    CallPlatform = 5,
}

pub fn native_name(number: u32) -> Option<&'static str> {
    match number {
        0 => Some("index"),
        1 => Some("fprintf"),
        2 => Some("consolePrint"),
        3 => Some("error"),
        4 => Some("syscall"),
        5 => Some("callPlatform"),
        _ => None,
    }
}

/// A syscall invocation: trap number followed by its argument words.
/// Port of `QvmSyscall` words (`compat/qvm/interpreter.ts`): the
/// syscall number comes first, then its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrapCall {
    pub number: i32,
    pub args: Vec<i32>,
}

/// Argument count for the subset trap table (arity is fixed per trap).
/// Unknown traps have no arity and fault.
pub fn trap_arity(number: i32) -> Option<usize> {
    Some(match number {
        0 => 0, // index
        1 => 3, // fprintf
        2 => 1, // consolePrint
        3 => 1, // error
        4 => 0, // syscall
        5 => 1, // callPlatform
        _ => return None,
    })
}

/// Pure host-side dispatch for traps that need no guest state.
/// `error` never returns (host faults); `syscall` needs the recursive
/// path and faults here.
pub fn dispatch_trap(call: &TrapCall) -> Result<i32, String> {
    match call.number {
        0 => Ok(0),
        1 | 2 | 5 => Ok(0),
        3 => Err("guest error trap".to_string()),
        4 => Err("recursive syscall requires host invoke".to_string()),
        other => Err(format!("unknown trap {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_traps() {
        assert_eq!(native_name(2), Some("consolePrint"));
        assert_eq!(native_name(99), None);
    }

    #[test]
    fn arity_and_dispatch() {
        assert_eq!(trap_arity(2), Some(1));
        assert_eq!(trap_arity(42), None);
        assert_eq!(
            dispatch_trap(&TrapCall {
                number: 0,
                args: vec![]
            })
            .unwrap(),
            0
        );
        assert!(dispatch_trap(&TrapCall {
            number: 3,
            args: vec![0]
        })
        .is_err());
    }
}
