// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM client audio argument kernels.
//! Pure argument rules of `src/compat/qvm/client-audio-syscalls.ts`
//! (`qvmClientAudioSyscall`): entity range validation, compressed
//! registration flag by ABI profile, and clearing looped sounds.

/// Q3 entity range for free-standing sounds (origin 0).
pub const ENTITY_NUM_MAX: i32 = 1024;

/// Validate the entity number for a free-standing sound.
///
/// Returns `Err(detail)` when the drop-`Engine_error` applies.
pub fn validate_free_entity(entity: i32) -> Result<(), String> {
    if entity < 0 || entity > ENTITY_NUM_MAX {
        Err(format!("S_StartSound: bad entitynum {entity}"))
    } else {
        Ok(())
    }
}

/// Whether registration treats the sound as compressed.
///
/// Compression only applies under the modern ABI profile with a nonzero flag.
pub fn register_compressed(modern: bool, flag: i32) -> bool {
    modern && flag != 0
}

/// Whether clearing looped sounds kills all channels.
///
/// Legacy profiles always clear all; modern profiles honor the flag.
pub fn clear_all_loops(modern: bool, flag: i32) -> bool {
    !modern || flag != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_range() {
        assert_eq!(ENTITY_NUM_MAX, 1024);
        assert!(validate_free_entity(0).is_ok());
        assert!(validate_free_entity(1024).is_ok());
        assert_eq!(
            validate_free_entity(-1),
            Err("S_StartSound: bad entitynum -1".to_string())
        );
        assert!(validate_free_entity(1025).is_err());
    }

    #[test]
    fn compressed_flag() {
        assert!(register_compressed(true, 1));
        assert!(!register_compressed(true, 0));
        assert!(!register_compressed(false, 1));
    }

    #[test]
    fn clear_all_semantics() {
        assert!(clear_all_loops(false, 0));
        assert!(clear_all_loops(true, 1));
        assert!(!clear_all_loops(true, 0));
    }
}
