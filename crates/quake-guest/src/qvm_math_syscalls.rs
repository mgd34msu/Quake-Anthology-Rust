// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM scalar math traps.
//! Port of `src/compat/qvm/math-syscalls.ts` (`qvmMathSyscall`): the
//! Quake III scalar traps from `cl_cgame.c`, `cl_ui.c`, `sv_game.c`,
//! plus `Q_acos` from `qcommon/common.c`.

use quake_core::numeric::float32_to_bits;

/// Which QVM service owns the trap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmRole {
    Game,
    Cgame,
    Ui,
}

fn bits32(value: f32) -> i32 {
    float32_to_bits(value) as i32
}

fn word(words: &[u8], offset: usize) -> u32 {
    let bytes: [u8; 4] = words[offset..offset + 4].try_into().unwrap();
    u32::from_le_bytes(bytes)
}

fn float_word(words: &[u8], offset: usize) -> f32 {
    f32::from_bits(word(words, offset))
}

/// `qvmMathSyscall`. Null (`None`) means this trap belongs to another
/// service, not a successful zero result.
pub fn qvm_math_syscall(role: QvmRole, words: &[u8]) -> Option<i32> {
    let trap = word(words, 0) as i32;
    match trap {
        103 => Some(bits32(float_word(words, 4).sin())),
        104 => Some(bits32(float_word(words, 4).cos())),
        105 => Some(bits32(float_word(words, 4).atan2(float_word(words, 8)))),
        106 => Some(bits32(float_word(words, 4).sqrt())),
        107 => match role {
            QvmRole::Game => None,
            _ => Some(bits32(float_word(words, 4).floor())),
        },
        108 => match role {
            QvmRole::Game => None,
            _ => Some(bits32(float_word(words, 4).ceil())),
        },
        110 => match role {
            QvmRole::Game => Some(bits32(float_word(words, 4).floor())),
            _ => None,
        },
        111 => match role {
            QvmRole::Ui => None,
            QvmRole::Game => Some(bits32(float_word(words, 4).ceil())),
            QvmRole::Cgame => {
                // Source clamps the result, not the input, and returns
                // +PI for either end.
                let angle = float_word(words, 4).acos();
                let clamped = if angle > std::f32::consts::PI || angle < -std::f32::consts::PI {
                    std::f32::consts::PI
                } else {
                    angle
                };
                Some(bits32(clamped))
            }
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(trap: i32, args: &[f32]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&trap.to_le_bytes());
        for value in args {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out
    }

    #[test]
    fn dispatches_plain_traps() {
        assert_eq!(
            qvm_math_syscall(QvmRole::Game, &words(103, &[0.0])),
            Some(bits32(0.0f32.sin()))
        );
        assert_eq!(
            qvm_math_syscall(QvmRole::Cgame, &words(106, &[9.0])),
            Some(bits32(3.0f32))
        );
        assert_eq!(qvm_math_syscall(QvmRole::Game, &words(999, &[])), None);
    }

    #[test]
    fn gates_roles_for_shared_traps() {
        assert_eq!(qvm_math_syscall(QvmRole::Game, &words(107, &[1.7])), None);
        assert_eq!(
            qvm_math_syscall(QvmRole::Ui, &words(107, &[1.7])),
            Some(bits32(1.0f32))
        );
        assert_eq!(qvm_math_syscall(QvmRole::Cgame, &words(110, &[1.7])), None);
        assert_eq!(
            qvm_math_syscall(QvmRole::Game, &words(110, &[1.7])),
            Some(bits32(1.0f32))
        );
        assert_eq!(qvm_math_syscall(QvmRole::Ui, &words(111, &[0.0])), None);
        assert_eq!(
            qvm_math_syscall(QvmRole::Game, &words(111, &[0.0])),
            Some(bits32(0.0f32.ceil()))
        );
    }

    #[test]
    fn clamps_acos_result() {
        // Out-of-domain input yields NaN, which the source clamp
        // passes through (NaN comparisons are false).
        assert_eq!(
            qvm_math_syscall(QvmRole::Cgame, &words(111, &[2.0])),
            Some(bits32(2.0f32.acos()))
        );
        assert_ne!(
            qvm_math_syscall(QvmRole::Cgame, &words(111, &[2.0])),
            Some(bits32(std::f32::consts::PI))
        );
        assert_eq!(
            qvm_math_syscall(QvmRole::Cgame, &words(111, &[0.0])),
            Some(bits32(0.0f32.acos()))
        );
    }
}
