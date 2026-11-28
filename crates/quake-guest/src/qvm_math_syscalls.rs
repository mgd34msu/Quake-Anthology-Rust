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
