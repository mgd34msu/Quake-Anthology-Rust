// SPDX-License-Identifier: GPL-2.0-or-later
//! Original Quake II game/g_save.c raw struct records.
//! Port of `src/persistence/q2-classic.ts` (`decodeQ2ClassicGame`,
//! `encodeQ2ClassicGame`, `decodeQ2ClassicLevel`, `encodeQ2ClassicLevel`,
//! `restoreQ2ClassicRecord`).

use crate::save_value::SaveFormatError;

/// One native save field.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicSaveField {
    pub name: String,
    pub offset: i64,
    pub kind: String,
}

/// One native record layout.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicRecordLayout {
    pub byte_length: usize,
    pub fields: Vec<Q2ClassicSaveField>,
}

/// Native save structs are build/ABI dependent. The game module supplies
/// its verified layout.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicSaveLayout {
    pub module_id: String,
    pub pointer_bytes: i64,
    pub game_bytes: usize,
    pub client_count_offset: usize,
    pub client: Q2ClassicRecordLayout,
    pub level: Q2ClassicRecordLayout,
    pub entity: Q2ClassicRecordLayout,
}

/// One saved source string (relative offset + bytes).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicString {
    pub field: String,
    pub bytes: Option<Vec<u8>>,
}

/// One saved reference index.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicReference {
    pub field: String,
    pub index: i32,
}

/// One saved native record.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicRecord {
    pub bytes: Vec<u8>,
    pub strings: Vec<Q2ClassicString>,
    pub references: Vec<Q2ClassicReference>,
}

/// Decoded game save.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicGameSave {
    pub build_date: Vec<u8>,
    pub game: Vec<u8>,
    pub clients: Vec<Q2ClassicRecord>,
}

/// Decoded level save.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicLevelSave {
    pub function_base: u64,
    pub level: Q2ClassicRecord,
    pub entities: Vec<(i32, Q2ClassicRecord)>,
}

fn err(path: &str, message: &str) -> SaveFormatError {
    SaveFormatError {
        path: path.to_string(),
        message: message.to_string(),
    }
}

fn record_size(record: &Q2ClassicRecord) -> usize {
    record.bytes.len()
        + record
            .strings
            .iter()
            .map(|string| string.bytes.as_ref().map_or(0, Vec::len))
            .sum::<usize>()
}

fn field_offset(bytes: &[u8], field: &Q2ClassicSaveField) -> Result<usize, SaveFormatError> {
    let offset = field.offset;
    if offset < 0 || offset as usize + 4 > bytes.len() {
        return Err(err(&field.name, "save field is outside its native struct"));
    }
    Ok(offset as usize)
}

fn read_i32_le(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]])
}

struct ClassicReader<'a> {
    bytes: &'a [u8],
    offset: usize,
    context: String,
}

impl<'a> ClassicReader<'a> {
    fn new(bytes: &'a [u8], context: String) -> Self {
        Self {
            bytes,
            offset: 0,
            context,
        }
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }

    fn read_bytes(&mut self, length: usize) -> Result<&'a [u8], SaveFormatError> {
        if self.remaining() < length {
            return Err(err(&self.context, "truncated native save"));
        }
        let slice = &self.bytes[self.offset..self.offset + length];
        self.offset += length;
        Ok(slice)
    }

    fn read_i32(&mut self) -> Result<i32, SaveFormatError> {
        let bytes = self.read_bytes(4)?;
        Ok(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn read_u32(&mut self) -> Result<u32, SaveFormatError> {
        let bytes = self.read_bytes(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }
}

fn read_record(
    reader: &mut ClassicReader<'_>,
    layout: &Q2ClassicRecordLayout,
) -> Result<Q2ClassicRecord, SaveFormatError> {
    let bytes = reader.read_bytes(layout.byte_length)?.to_vec();
    let mut strings = Vec::new();
    let mut references = Vec::new();
    for field in &layout.fields {
        let offset = field_offset(&bytes, field)?;
        let value = read_i32_le(&bytes, offset);
        if field.kind == "string" {
            let string = if value == 0 {
                None
            } else {
                let tail = reader
                    .read_bytes(value as usize)
                    .map_err(|_| err(&field.name, "source string lacks a NUL terminator"))?;
                if tail.last() != Some(&0) {
                    return Err(err(&field.name, "source string lacks a NUL terminator"));
                }
                Some(tail.to_vec())
            };
            strings.push(Q2ClassicString {
                field: field.name.clone(),
                bytes: string,
            });
        } else {
            references.push(Q2ClassicReference {
                field: field.name.clone(),
                index: value,
            });
        }
    }
    Ok(Q2ClassicRecord {
        bytes,
        strings,
        references,
    })
}

fn write_record(
    out: &mut Vec<u8>,
    record: &Q2ClassicRecord,
    layout: &Q2ClassicRecordLayout,
) -> Result<(), SaveFormatError> {
    if record.bytes.len() != layout.byte_length {
        return Err(err("q2-record", "native struct size mismatch"));
    }
    let mut bytes = record.bytes.clone();
    let mut tails: Vec<Vec<u8>> = Vec::new();
    for field in &layout.fields {
        let offset = field_offset(&bytes, field)?;
        if field.kind == "string" {
            let string = record
                .strings
                .iter()
                .find(|candidate| candidate.field == field.name)
                .ok_or_else(|| err(&field.name, "missing native saved string"))?;
            if let Some(tail) = &string.bytes {
                if tail.last() != Some(&0) {
                    return Err(err(&field.name, "source string lacks a NUL terminator"));
                }
            }
            let length = string.bytes.as_ref().map_or(0, Vec::len) as i32;
            bytes[offset..offset + 4].copy_from_slice(&length.to_le_bytes());
            if let Some(tail) = &string.bytes {
                tails.push(tail.clone());
            }
        } else {
            let reference = record
                .references
                .iter()
                .find(|candidate| candidate.field == field.name)
                .ok_or_else(|| err(&field.name, "missing native saved reference"))?;
            bytes[offset..offset + 4].copy_from_slice(&reference.index.to_le_bytes());
        }
    }
    out.extend_from_slice(&bytes);
    for tail in tails {
        out.extend_from_slice(&tail);
    }
    Ok(())
}

/// Decode a classic `game.ssv`.
pub fn decode_q2_classic_game(
    bytes: &[u8],
    layout: &Q2ClassicSaveLayout,
) -> Result<Q2ClassicGameSave, SaveFormatError> {
    let mut reader = ClassicReader::new(bytes, format!("{}/game.ssv", layout.module_id));
    let build_date = reader.read_bytes(16)?.to_vec();
    let game = reader.read_bytes(layout.game_bytes)?.to_vec();
    let count_field = Q2ClassicSaveField {
        name: "game.maxclients".to_string(),
        offset: layout.client_count_offset as i64,
        kind: "client".to_string(),
    };
    let count_offset = field_offset(&game, &count_field)?;
    let count = read_i32_le(&game, count_offset);
    if count < 0 || count as usize > reader.remaining() / layout.client.byte_length {
        return Err(err("game.maxclients", "client count exceeds save bytes"));
    }
    let mut clients = Vec::new();
    for _ in 0..count {
        clients.push(read_record(&mut reader, &layout.client)?);
    }
    if reader.remaining() != 0 {
        return Err(err("game.ssv", "unconsumed bytes indicate a mismatched native layout"));
    }
    Ok(Q2ClassicGameSave {
        build_date,
        game,
        clients,
    })
}

/// Encode a classic `game.ssv`.
pub fn encode_q2_classic_game(
    save: &Q2ClassicGameSave,
    layout: &Q2ClassicSaveLayout,
) -> Result<Vec<u8>, SaveFormatError> {
    if save.build_date.len() != 16 || save.game.len() != layout.game_bytes {
        return Err(err("game.ssv", "native game header size mismatch"));
    }
    let mut game = save.game.clone();
    let count_field = Q2ClassicSaveField {
        name: "game.maxclients".to_string(),
        offset: layout.client_count_offset as i64,
        kind: "client".to_string(),
    };
    let count_offset = field_offset(&game, &count_field)?;
    game[count_offset..count_offset + 4]
        .copy_from_slice(&(save.clients.len() as i32).to_le_bytes());
    let mut out = save.build_date.clone();
    out.extend_from_slice(&game);
    for client in &save.clients {
        write_record(&mut out, client, &layout.client)?;
    }
    Ok(out)
}

/// Decode a classic `level.sav`.
pub fn decode_q2_classic_level(
    bytes: &[u8],
    layout: &Q2ClassicSaveLayout,
) -> Result<Q2ClassicLevelSave, SaveFormatError> {
    let mut reader = ClassicReader::new(bytes, format!("{}/level.sav", layout.module_id));
    if reader.read_i32()? != layout.entity.byte_length as i32 {
        return Err(err("level.sav", "native edict size mismatch"));
    }
    let low = reader.read_u32()? as u64;
    let function_base = if layout.pointer_bytes == 8 {
        low | ((reader.read_u32()? as u64) << 32)
    } else {
        low
    };
    let level = read_record(&mut reader, &layout.level)?;
    let mut entities = Vec::new();
    loop {
        let slot = reader.read_i32()?;
        if slot == -1 {
            break;
        }
        if slot < 0 {
            return Err(err("level.sav", "invalid native edict slot"));
        }
        entities.push((slot, read_record(&mut reader, &layout.entity)?));
    }
    if reader.remaining() != 0 {
        return Err(err("level.sav", "unconsumed bytes indicate a mismatched native layout"));
    }
    Ok(Q2ClassicLevelSave {
        function_base,
        level,
        entities,
    })
}

/// Encode a classic `level.sav`.
pub fn encode_q2_classic_level(
    save: &Q2ClassicLevelSave,
    layout: &Q2ClassicSaveLayout,
) -> Result<Vec<u8>, SaveFormatError> {
    let mut out = Vec::new();
    out.extend_from_slice(&(layout.entity.byte_length as i32).to_le_bytes());
    out.extend_from_slice(&(save.function_base as u32).to_le_bytes());
    if layout.pointer_bytes == 8 {
        out.extend_from_slice(&((save.function_base >> 32) as u32).to_le_bytes());
    }
    write_record(&mut out, &save.level, &layout.level)?;
    for (slot, record) in &save.entities {
        out.extend_from_slice(&slot.to_le_bytes());
        write_record(&mut out, record, &layout.entity)?;
    }
    out.extend_from_slice(&(-1i32).to_le_bytes());
    Ok(out)
}

/// Resolves saved indexes/relative offsets into the restoring guest
/// owner's address space. `strings` and `references` map field names to
/// restored pointers.
pub fn restore_q2_classic_record(
    record: &Q2ClassicRecord,
    layout: &Q2ClassicRecordLayout,
    pointer_bytes: i64,
    strings: &[(String, u64)],
    references: &[(String, u64)],
) -> Result<Vec<u8>, SaveFormatError> {
    if record.bytes.len() != layout.byte_length {
        return Err(err("q2-record", "native struct size mismatch"));
    }
    let mut bytes = record.bytes.clone();
    // 8-byte pointers admit every u64; check with u128 for uniform code.
    let limit: u128 = if pointer_bytes == 4 {
        1u128 << 32
    } else {
        1u128 << 64
    };
    for field in &layout.fields {
        let offset = field_offset(&bytes, field)?;
        let pointer = if field.kind == "string" {
            let saved = record
                .strings
                .iter()
                .find(|string| string.field == field.name)
                .ok_or_else(|| err(&field.name, "missing source string relocation"))?;
            let _ = saved;
            strings
                .iter()
                .find(|(name, _)| name == &field.name)
                .map(|(_, pointer)| *pointer)
                .ok_or_else(|| err(&field.name, "missing source string relocation"))?
        } else {
            let saved = record
                .references
                .iter()
                .find(|reference| reference.field == field.name)
                .ok_or_else(|| err(&field.name, "missing source pointer relocation"))?;
            let _ = saved;
            references
                .iter()
                .find(|(name, _)| name == &field.name)
                .map(|(_, pointer)| *pointer)
                .ok_or_else(|| err(&field.name, "missing source pointer relocation"))?
        };
        if pointer as u128 >= limit {
            return Err(err(&field.name, "restored pointer exceeds guest ABI"));
        }
        if pointer_bytes == 4 {
            bytes[offset..offset + 4].copy_from_slice(&(pointer as u32).to_le_bytes());
        } else {
            bytes[offset..offset + 8].copy_from_slice(&pointer.to_le_bytes());
        }
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save_layout() -> Q2ClassicSaveLayout {
        Q2ClassicSaveLayout {
            module_id: "q2:classic".to_string(),
            pointer_bytes: 4,
            game_bytes: 8,
            client_count_offset: 4,
            client: Q2ClassicRecordLayout {
                byte_length: 8,
                fields: vec![
                    Q2ClassicSaveField { name: "name".to_string(), offset: 0, kind: "string".to_string() },
                    Q2ClassicSaveField { name: "next".to_string(), offset: 4, kind: "client".to_string() },
                ],
            },
            level: Q2ClassicRecordLayout { byte_length: 4, fields: vec![] },
            entity: Q2ClassicRecordLayout { byte_length: 4, fields: vec![] },
        }
    }

    fn record(string_bytes: Option<Vec<u8>>) -> Q2ClassicRecord {
        Q2ClassicRecord {
            bytes: vec![3, 0, 0, 0, 1, 0, 0, 0],
            strings: vec![Q2ClassicString {
                field: "name".to_string(),
                bytes: string_bytes,
            }],
            references: vec![Q2ClassicReference {
                field: "next".to_string(),
                index: 1,
            }],
        }
    }

    #[test]
    fn game_round_trip() {
        let layout = save_layout();
        let save = Q2ClassicGameSave {
            build_date: vec![0u8; 16],
            game: vec![0u8; 8],
            clients: vec![record(Some(b"bob\0".to_vec()))],
        };
        let bytes = encode_q2_classic_game(&save, &layout).unwrap();
        assert_eq!(bytes[16 + 4..16 + 8], 1u32.to_le_bytes());
        let decoded = decode_q2_classic_game(&bytes, &layout).unwrap();
        assert_eq!(decoded.clients.len(), 1);
        assert_eq!(decoded.clients[0].strings[0].bytes, Some(b"bob\0".to_vec()));
        assert_eq!(decoded.clients[0].references[0].index, 1);
        let bad = encode_q2_classic_game(
            &Q2ClassicGameSave {
                build_date: vec![0u8; 4],
                ..save
            },
            &layout,
        );
        assert!(bad.is_err());
    }

    #[test]
    fn level_round_trip() {
        let layout = save_layout();
        let empty = Q2ClassicRecord {
            bytes: vec![0u8; 4],
            strings: vec![],
            references: vec![],
        };
        let save = Q2ClassicLevelSave {
            function_base: 0x1234,
            level: empty.clone(),
            entities: vec![(3, empty)],
        };
        let bytes = encode_q2_classic_level(&save, &layout).unwrap();
        let decoded = decode_q2_classic_level(&bytes, &layout).unwrap();
        assert_eq!(decoded.function_base, 0x1234);
        assert_eq!(decoded.entities.len(), 1);
        assert_eq!(decoded.entities[0].0, 3);
        let restored = restore_q2_classic_record(
            &decoded.entities[0].1,
            &layout.entity,
            4,
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(restored.len(), 4);
    }
}
