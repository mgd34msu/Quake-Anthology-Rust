// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM SnapVector syscall.
//! Port of `src/compat/qvm/snap-vector-syscalls.ts`
//! (`qvmSnapVectorSyscall`): `Sys_SnapVector` from
//! `unix/snapvector.nasm` through `G_SNAPVECTOR` in
//! `server/sv_game.c` and `CG_SNAPVECTOR` in `client/cl_cgame.c`.
//! Copyright (C) 1999-2005 Id Software, Inc. GPL-2.0-or-later.
//!
//! Selected Linux i386 x87 profile: cw037F nearest-even, masked
//! exceptions, signed dword fistp/fild, then binary32 fstp. This
//! is not the C rint profile.

use crate::qvm_memory::QvmMemory;

/// Nearest-even snap of one component to a signed dword; outsiders
/// clamp to the indefinite value.
pub fn snap_component(value: f32) -> i32 {
    let lower = value.floor();
    let fraction = value - lower;
    let integer = if fraction < 0.5 {
        lower
    } else if fraction > 0.5 {
        lower + 1.0
    } else if (lower % 2.0) == 0.0 {
        lower
    } else {
        lower + 1.0
    };
    if !integer.is_finite() || integer < -2147483648.0 || integer > 2147483647.0 {
        -2147483648
    } else {
        integer as i32
    }
}

/// `qvmSnapVectorSyscall`. Null (`None`) means another service owns
/// the trap or the role.
pub fn qvm_snap_vector_syscall(
    role: crate::qvm_math_syscalls::QvmRole,
    memory: &mut QvmMemory,
    words: &[u8],
) -> Result<Option<i32>, String> {
    use crate::qvm_math_syscalls::QvmRole;
    if role == QvmRole::Ui {
        return Ok(None);
    }
    let trap = i32::from_le_bytes(words[0..4].try_into().unwrap());
    let expected = if role == QvmRole::Game { 42 } else { 71 };
    if trap != expected {
        return Ok(None);
    }
    let word = i32::from_le_bytes(words[4..8].try_into().unwrap());
    let Some(offset) = memory.pointer(word)? else {
        return Err("QVM SnapVector requires a nonnull pointer".to_string());
    };
    // Publish each component before reaching the next read.
    for delta in [0usize, 4, 8] {
        let raw = u32::from_le_bytes(memory.bytes()[offset + delta..offset + delta + 4].try_into().unwrap());
        let snapped = snap_component(f32::from_bits(raw));
        memory.write_i32_le(offset + delta, snapped)?;
    }
    Ok(Some(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_math_syscalls::QvmRole;

    fn trap(trap: i32, pointer: i32) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&trap.to_le_bytes());
        out.extend_from_slice(&pointer.to_le_bytes());
        out
    }

    #[test]
    fn snaps_ties_to_even() {
        assert_eq!(snap_component(2.5), 2);
        assert_eq!(snap_component(3.5), 4);
        assert_eq!(snap_component(-2.5), -2);
        assert_eq!(snap_component(2.4), 2);
        assert_eq!(snap_component(2.6), 3);
        assert_eq!(snap_component(1e30), -2147483648);
    }

    #[test]
    fn snaps_vector_in_place() {
        let mut memory = QvmMemory::new(vec![0u8; 64]).unwrap();
        let mut data = Vec::new();
        for value in [2.5f32, 3.5, -2.5] {
            data.extend_from_slice(&value.to_le_bytes());
        }
        memory.write_bytes(4, &data).unwrap();
        assert_eq!(
            qvm_snap_vector_syscall(QvmRole::Game, &mut memory, &trap(42, 4)).unwrap(),
            Some(0)
        );
        let bytes = memory.bytes();
        for (index, expected) in [2i32, 4, -2].iter().enumerate() {
            let offset = 4 + index * 4;
            assert_eq!(
                i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()),
                *expected
            );
        }
    }

    #[test]
    fn rejects_wrong_role_and_trap() {
        let mut memory = QvmMemory::new(vec![0u8; 64]).unwrap();
        assert_eq!(
            qvm_snap_vector_syscall(QvmRole::Ui, &mut memory, &trap(42, 1)).unwrap(),
            None
        );
        assert_eq!(
            qvm_snap_vector_syscall(QvmRole::Cgame, &mut memory, &trap(42, 1)).unwrap(),
            None
        );
    }
}
