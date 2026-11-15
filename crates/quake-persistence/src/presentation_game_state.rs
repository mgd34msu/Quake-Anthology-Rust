// SPDX-License-Identifier: GPL-2.0-or-later
//! Presentation game-state checkpoint.
//! Port of `capturePresentationGameState` / `readPresentationGameState`
//! from `src/compat/qvm/mod-presentation-checkpoint.ts`.
//! The snapshot/scene halves need QVM memory and actor resolution.

use crate::save_value::{SaveFormatError, SaveReader};

/// `SourceGameStateRecord` offsets/data extents.
pub const GAME_STATE_OFFSETS: usize = 1024;
/// `SourceGameStateRecord` data extent.
pub const GAME_STATE_DATA: usize = 16000;

/// `SourceGameStateRecord` in `src/network/q3/game-state.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceGameStateRecord {
    pub string_offsets: [i32; GAME_STATE_OFFSETS],
    pub string_data: Vec<u8>,
    pub data_count: i64,
}

/// `readPresentationGameState`: validates the string-table extents.
pub fn read_presentation_game_state(
    reader: &SaveReader<'_>,
) -> Result<SourceGameStateRecord, SaveFormatError> {
    let offsets = reader
        .field("stringOffsets")?
        .list(|item| item.integer(0))?;
    let data = reader.field("stringData")?.bytes()?;
    let count = reader.field("dataCount")?.integer(0)?;
    if offsets.len() != GAME_STATE_OFFSETS
        || data.len() != GAME_STATE_DATA
        || count > GAME_STATE_DATA as i64
        || offsets.iter().any(|offset| *offset >= count.max(1))
    {
        return reader.fail("invalid source gameState extent");
    }
    let mut string_offsets = [0i32; GAME_STATE_OFFSETS];
    for (index, offset) in offsets.into_iter().enumerate() {
        string_offsets[index] = offset as i32;
    }
    Ok(SourceGameStateRecord {
        string_offsets,
        string_data: data,
        data_count: count,
    })
}

#[cfg(test)]
mod presentation_game_state_tests {
    use super::*;

    fn state_value() -> serde_json::Value {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        let bytes_text = format!("bytes:{}", STANDARD.encode(vec![0u8; GAME_STATE_DATA]));
        serde_json::json!({
            "stringOffsets": vec![0; GAME_STATE_OFFSETS],
            "stringData": bytes_text,
            "dataCount": 0,
        })
    }

    #[test]
    fn reads_valid_state() {
        let value = state_value();
        let state = read_presentation_game_state(&SaveReader::with_path(&value, "g")).unwrap();
        assert_eq!(state.data_count, 0);
        assert_eq!(state.string_data.len(), GAME_STATE_DATA);
    }

    #[test]
    fn rejects_bad_extents() {
        let short_offsets = serde_json::json!({
            "stringOffsets": vec![0; 100],
            "stringData": vec![0u8; GAME_STATE_DATA],
            "dataCount": 0,
        });
        assert!(read_presentation_game_state(&SaveReader::with_path(&short_offsets, "g")).is_err());
        let mut big_count = state_value();
        big_count["dataCount"] = serde_json::json!(20000);
        assert!(read_presentation_game_state(&SaveReader::with_path(&big_count, "g")).is_err());
    }
}
