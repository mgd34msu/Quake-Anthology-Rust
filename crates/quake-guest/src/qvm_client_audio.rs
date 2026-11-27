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
    if !(0..=ENTITY_NUM_MAX).contains(&entity) {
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
