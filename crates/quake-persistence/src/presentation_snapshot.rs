// SPDX-License-Identifier: GPL-2.0-or-later
//! Presentation snapshot readers.
//! Port of `readPresentationGameState` / part of
//! `readPresentationSnapshot` in
//! `compat/qvm/mod-presentation-checkpoint.ts`. The QVM entity/
//! player decodes route through `player-record`/`entity-record`
//! and stay with their owners.

use crate::save_value::{SaveFormatError, SaveReader};

type Result<T> = std::result::Result<T, SaveFormatError>;

/// `SourceGameStateRecord` (string offsets + data).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameStateRecord {
    pub string_offsets: Vec<i64>,
    pub string_data: Vec<u8>,
    pub data_count: i64,
}

/// `readPresentationGameState` in
/// `compat/qvm/mod-presentation-checkpoint.ts`.
pub fn read_presentation_game_state(reader: &SaveReader<'_>) -> Result<GameStateRecord> {
    let offsets = reader.field("stringOffsets")?.list(|item| item.integer(0))?;
    let data = reader
        .field("stringData")?
        .bytes()?;
    let count = reader.field("dataCount")?.integer(0)?;
    if offsets.len() != 1024
        || data.len() != 16000
        || count > 16000
        || offsets.iter().any(|offset| *offset >= count.max(1))
    {
        return reader.fail("invalid source gameState extent");
    }
    Ok(GameStateRecord {
        string_offsets: offsets,
        string_data: data,
        data_count: count,
    })
}

/// `capturePresentationGameState` in
/// `compat/qvm/mod-presentation-checkpoint.ts`.
pub fn capture_presentation_game_state(state: &GameStateRecord) -> GameStateRecord {
    GameStateRecord {
        string_offsets: state.string_offsets.clone(),
        string_data: state.string_data.clone(),
        data_count: state.data_count,
    }
}

/// Snapshot header fields validatable from bytes alone
/// (`readPresentationSnapshot` in
/// `compat/qvm/mod-presentation-checkpoint.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotHeader {
    pub number: i64,
    pub flags: i32,
    pub server_time: i32,
    pub area_mask: [u8; 32],
    pub entity_count: i64,
    pub server_command_sequence: i32,
}

/// Snapshot extent + header half of `readPresentationSnapshot`.
pub fn read_presentation_snapshot_header(
    reader: &SaveReader<'_>,
    snapshot_bytes: usize,
    player_size: usize,
) -> Result<SnapshotHeader> {
    let number = reader.field("number")?.integer(0)?;
    let bytes = reader.field("bytes")?.bytes()?;
    if bytes.len() != snapshot_bytes {
        return reader.fail("invalid source snapshot extent");
    }
    let view = |offset: usize| -> i32 {
        i32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    };
    let count = view(44 + player_size) as i64;
    if !(0..=256).contains(&count) {
        return reader.fail("invalid source snapshot entity count");
    }
    let mut area_mask = [0u8; 32];
    area_mask.copy_from_slice(&bytes[12..44]);
    Ok(SnapshotHeader {
        number,
        flags: view(0),
        server_time: view(8),
        area_mask,
        entity_count: count,
        server_command_sequence: view(bytes.len() - 4),
    })
}

/// `readPresentationSnapshot` extent rule alone: byte length must
/// match the ABI snapshot size.
pub fn check_snapshot_extent(reader: &SaveReader<'_>, snapshot_bytes: usize) -> Result<()> {
    let bytes = reader.field("bytes")?.bytes()?;
    if bytes.len() != snapshot_bytes {
        return reader.fail("invalid source snapshot extent");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn game_state_extent() {
        let valid = json!({
            "stringOffsets": vec![0; 1024],
            "stringData": crate::save_value::bytes_json(&vec![0u8; 16000]),
            "dataCount": 16000,
        });
        let state = read_presentation_game_state(&SaveReader::new(&valid)).unwrap();
        assert_eq!(state.data_count, 16000);
        let bad = json!({
            "stringOffsets": vec![0; 512],
            "stringData": crate::save_value::bytes_json(&vec![0u8; 16000]),
            "dataCount": 0,
        });
        assert!(read_presentation_game_state(&SaveReader::new(&bad)).is_err());
    }

    #[test]
    fn snapshot_header() {
        let valid = json!({
            "number": 3,
            "bytes": crate::save_value::bytes_json(&vec![0u8; 64]),
        });
        let header = read_presentation_snapshot_header(&SaveReader::new(&valid), 64, 12).unwrap();
        assert_eq!(header.number, 3);
        assert_eq!(header.entity_count, 0);
    }
}
