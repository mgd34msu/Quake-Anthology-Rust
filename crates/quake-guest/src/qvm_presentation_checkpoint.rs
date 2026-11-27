// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM presentation checkpoint validation.
//! Port of the extent checks in
//! `src/compat/qvm/mod-presentation-checkpoint.ts`
//! (`readPresentationGameState`, `readPresentationSnapshot`,
//! scene baseline depth).

/// Configstring slots.
pub const STRING_OFFSET_COUNT: usize = 1024;

/// Configstring data bytes.
pub const STRING_DATA_BYTES: usize = 16_000;

/// Maximum snapshot entities.
pub const MAX_SNAPSHOT_ENTITIES: i32 = 256;

/// Maximum scene baseline nesting.
pub const MAX_BASELINE_DEPTH: usize = 1;

/// `readPresentationGameState` extent check.
pub fn check_game_state(
    offsets_len: usize,
    data_len: usize,
    count: i64,
    offsets: &[i64],
) -> Result<(), String> {
    if offsets_len != STRING_OFFSET_COUNT
        || data_len != STRING_DATA_BYTES
        || count > STRING_DATA_BYTES as i64
        || offsets.iter().any(|offset| *offset >= count.max(1))
    {
        return Err("invalid source gameState extent".to_string());
    }
    Ok(())
}

/// `readPresentationSnapshot` entity-count check.
pub fn check_snapshot_entities(count: i32) -> Result<i32, String> {
    if !(0..=MAX_SNAPSHOT_ENTITIES).contains(&count) {
        return Err("invalid source snapshot entity count".to_string());
    }
    Ok(count)
}

/// `readSceneContext` depth check.
pub fn check_scene_depth(depth: usize) -> Result<usize, String> {
    if depth > MAX_BASELINE_DEPTH {
        return Err("nested scene baseline".to_string());
    }
    Ok(depth)
}
