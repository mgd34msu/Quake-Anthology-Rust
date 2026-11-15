// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM vector traps.
//! Port of `src/compat/qvm/vector-syscalls.ts`
//! (`qvmVectorSyscall`): vector traps from Quake III Arena
//! `sv_game.c` and `game/q_math.c`. Copyright (C) 1999-2005 Id
//! Software, Inc. GPL-2.0-or-later.
//!
//! Host SSE binary32 profile, with the double M_PI angle
//! constant and no FMA. Engine calls, not the q3lcc arithmetic
//! in `core/math.ts`.

use quake_contracts::math::Vec3;
use quake_core::math::{angle_vectors, dot3, perpendicular_vector};

use crate::qvm_math_syscalls::QvmRole;
use crate::qvm_memory::QvmMemory;

fn view(mem: &QvmMemory, word: i32, length: usize) -> Result<usize, String> {
    Ok(mem.span(word, length, 0)?.0)
}

fn read_vector(mem: &QvmMemory, offset: usize) -> Vec3 {
    let bytes = mem.bytes();
    Vec3 {
        x: f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()),
        y: f32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()),
        z: f32::from_le_bytes(bytes[offset + 8..offset + 12].try_into().unwrap()),
    }
}

fn write_vector(mem: &mut QvmMemory, offset: usize, value: Vec3) -> Result<(), String> {
    let mut data = Vec::new();
    data.extend_from_slice(&value.x.to_le_bytes());
    data.extend_from_slice(&value.y.to_le_bytes());
    data.extend_from_slice(&value.z.to_le_bytes());
    memory_write_bytes(mem, offset, &data)
}

fn memory_write_bytes(mem: &mut QvmMemory, offset: usize, data: &[u8]) -> Result<(), String> {
    mem.write_bytes(offset, data)?;
    Ok(())
}

fn optional_view(mem: &QvmMemory, word: i32) -> Result<Option<usize>, String> {
    if word == 0 {
        Ok(None)
    } else {
        Ok(Some(view(mem, word, 12)?))
    }
}

/// `qvmVectorSyscall`. Null (`None`) means another service owns
/// the trap or the role. Required spans preflight before writes.
pub fn qvm_vector_syscall(
    role: QvmRole,
    memory: &mut QvmMemory,
    words: &[u8],
) -> Result<Option<i32>, String> {
    if role != QvmRole::Game {
        return Ok(None);
    }
    let trap = i32::from_le_bytes(words[0..4].try_into().unwrap());
    match trap {
        107 => {
            let left_offset = view(memory, i32::from_le_bytes(words[4..8].try_into().unwrap()), 36)?;
            let right_offset = view(memory, i32::from_le_bytes(words[8..12].try_into().unwrap()), 36)?;
            let output_offset = view(memory, i32::from_le_bytes(words[12..16].try_into().unwrap()), 36)?;
            // C has no restrict here. Each assignment can change
            // later input reads.
            for row in 0..3 {
                for column in 0..3 {
                    let a = Vec3 {
                        x: read_component(memory, left_offset + row * 12),
                        y: read_component(memory, left_offset + row * 12 + 4),
                        z: read_component(memory, left_offset + row * 12 + 8),
                    };
                    let b = Vec3 {
                        x: read_component(memory, right_offset + column * 4),
                        y: read_component(memory, right_offset + column * 4 + 12),
                        z: read_component(memory, right_offset + column * 4 + 24),
                    };
                    write_component(memory, output_offset + row * 12 + column * 4, dot3(a, b))?;
                }
            }
            Ok(Some(0))
        }
        108 => {
            let angles = view(memory, i32::from_le_bytes(words[4..8].try_into().unwrap()), 12)?;
            let forward = optional_view(memory, i32::from_le_bytes(words[8..12].try_into().unwrap()))?;
            let right = optional_view(memory, i32::from_le_bytes(words[12..16].try_into().unwrap()))?;
            let up = optional_view(memory, i32::from_le_bytes(words[16..20].try_into().unwrap()))?;
            // Source captures every angle before publishing
            // forward, right, then up.
            let result = angle_vectors(read_vector(memory, angles));
            if let Some(offset) = forward {
                write_vector(memory, offset, result.forward)?;
            }
            if let Some(offset) = right {
                write_vector(memory, offset, result.right)?;
            }
            if let Some(offset) = up {
                write_vector(memory, offset, result.up)?;
            }
            Ok(Some(0))
        }
        109 => {
            let destination = view(memory, i32::from_le_bytes(words[4..8].try_into().unwrap()), 12)?;
            let source = read_vector(memory, view(memory, i32::from_le_bytes(words[8..12].try_into().unwrap()), 12)?);
            // q_math.c's non-Q3_VM assertion rejects a zero
            // projection denominator. Callers supply a normalized
            // vector; NaN is not zero.
            if dot3(source, source) == 0.0 {
                return Err("QVM PerpendicularVector has a zero projection denominator".to_string());
            }
            write_vector(memory, destination, perpendicular_vector(source))?;
            Ok(Some(0))
        }
        _ => Ok(None),
    }
}

fn read_component(memory: &QvmMemory, offset: usize) -> f32 {
    f32::from_le_bytes(memory.bytes()[offset..offset + 4].try_into().unwrap())
}

fn write_component(memory: &mut QvmMemory, offset: usize, value: f32) -> Result<(), String> {
    memory.write_bytes(offset, &value.to_le_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(values: &[i32]) -> Vec<u8> {
        values.iter().flat_map(|value| value.to_le_bytes()).collect()
    }

    fn put_vector(memory: &mut QvmMemory, offset: usize, value: Vec3) {
        let mut data = Vec::new();
        data.extend_from_slice(&value.x.to_le_bytes());
        data.extend_from_slice(&value.y.to_le_bytes());
        data.extend_from_slice(&value.z.to_le_bytes());
        memory.write_bytes(offset, &data).unwrap();
    }

    #[test]
    fn angle_vectors_trap_publishes_axes() {
        let mut memory = QvmMemory::new(vec![0u8; 256]).unwrap();
        put_vector(&mut memory, 4, Vec3 { x: 0.0, y: 0.0, z: 0.0 });
        assert_eq!(
            qvm_vector_syscall(QvmRole::Game, &mut memory, &words(&[108, 4, 32, 64, 96])).unwrap(),
            Some(0)
        );
        let forward = read_vector(&memory, 32);
        // Source captures every angle first: identity rotation
        // gives forward +X.
        assert!(forward.x > 0.99);
    }

    #[test]
    fn perpendicular_rejects_zero_denominator() {
        let mut memory = QvmMemory::new(vec![0u8; 64]).unwrap();
        put_vector(&mut memory, 8, Vec3 { x: 0.0, y: 0.0, z: 0.0 });
        assert!(
            qvm_vector_syscall(QvmRole::Game, &mut memory, &words(&[109, 4, 8]))
                .is_err()
        );
    }

    #[test]
    fn rejects_other_roles() {
        let mut memory = QvmMemory::new(vec![0u8; 64]).unwrap();
        assert_eq!(
            qvm_vector_syscall(QvmRole::Cgame, &mut memory, &words(&[108, 4, 0, 0, 0])).unwrap(),
            None
        );
    }
}
