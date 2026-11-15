// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM memset/memcpy/strncpy traps.
//! Port of `src/compat/qvm/memory-syscalls.ts`
//! (`qvmMemorySyscall`): memory traps from `server/sv_game.c`,
//! `client/cl_cgame.c` and `client/cl_ui.c`. Copyright (C)
//! 1999-2005 Id Software, Inc. GPL-2.0-or-later.

use crate::qvm_memory::QvmMemory;

/// `qvmMemorySyscall` over traps 100 (memset), 101 (memcpy) and
/// 102 (strncpy). Null (`None`) means another service owns the
/// trap. Negative counts reject before mutation.
pub fn qvm_memory_syscall(memory: &mut QvmMemory, words: &[u8]) -> Result<Option<i32>, String> {
    let trap = i32::from_le_bytes(words[0..4].try_into().unwrap());
    if !(100..=102).contains(&trap) {
        return Ok(None);
    }
    let destination = i32::from_le_bytes(words[4..8].try_into().unwrap());
    let source = i32::from_le_bytes(words[8..12].try_into().unwrap());
    let count = i32::from_le_bytes(words[12..16].try_into().unwrap());
    if count < 0 {
        return Err("QVM memory trap count is negative".to_string());
    }
    let count = count as usize;
    match trap {
        100 => {
            let (offset, _) = memory.span(destination, count, 0)?;
            memory.write_bytes(offset, &vec![(source as u8) & 255; count])?;
            Ok(Some(0))
        }
        101 => {
            let (destination_offset, _) = memory.span(destination, count, 0)?;
            let (source_offset, _) = memory.span(source, count, 0)?;
            if destination_offset != source_offset {
                let data = memory.bytes()[source_offset..source_offset + count].to_vec();
                memory.write_bytes(destination_offset, &data)?;
            }
            Ok(Some(0))
        }
        102 => {
            let (destination_offset, _) = memory.span(destination, count, 0)?;
            let Some(source_offset) = memory.pointer(source)? else {
                return Err("QVM strncpy requires a nonnull source pointer".to_string());
            };
            let window = &memory.bytes()[source_offset..source_offset + count];
            let copied = window.iter().position(|byte| *byte == 0).unwrap_or(count);
            let data = window[..copied].to_vec();
            memory.write_bytes(destination_offset, &data)?;
            if copied < count {
                memory.write_bytes(destination_offset + copied, &vec![0u8; count - copied])?;
            }
            Ok(Some(destination))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(trap: i32, destination: i32, source: i32, count: i32) -> Vec<u8> {
        let mut out = Vec::new();
        for value in [trap, destination, source, count] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out
    }

    #[test]
    fn memset_fills_region() {
        let mut memory = QvmMemory::new(vec![0u8; 64]).unwrap();
        assert_eq!(
            qvm_memory_syscall(&mut memory, &words(100, 4, 7, 8)).unwrap(),
            Some(0)
        );
        assert_eq!(&memory.bytes()[4..12], &[7u8; 8]);
    }

    #[test]
    fn memcpy_skips_self_copy() {
        let mut memory = QvmMemory::new(vec![0u8; 64]).unwrap();
        memory.write_bytes(1, &[1, 2, 3]).unwrap();
        assert_eq!(
            qvm_memory_syscall(&mut memory, &words(101, 1, 1, 3)).unwrap(),
            Some(0)
        );
        assert_eq!(
            qvm_memory_syscall(&mut memory, &words(101, 8, 1, 3)).unwrap(),
            Some(0)
        );
        assert_eq!(&memory.bytes()[8..11], &[1, 2, 3]);
    }

    #[test]
    fn strncpy_pads_with_zeros() {
        let mut memory = QvmMemory::new(vec![0u8; 64]).unwrap();
        memory.write_bytes(32, b"hi\0").unwrap();
        assert_eq!(
            qvm_memory_syscall(&mut memory, &words(102, 4, 32, 8)).unwrap(),
            Some(4)
        );
        assert_eq!(&memory.bytes()[4..12], b"hi\0\0\0\0\0\0");
    }

    #[test]
    fn rejects_unknown_and_negative() {
        let mut memory = QvmMemory::new(vec![0u8; 64]).unwrap();
        assert_eq!(
            qvm_memory_syscall(&mut memory, &words(999, 0, 0, 1)).unwrap(),
            None
        );
        assert!(
            qvm_memory_syscall(&mut memory, &words(100, 0, 0, -1)).is_err()
        );
    }
}
