// SPDX-License-Identifier: GPL-2.0-or-later
//! Engine-written metadata files of the two Quake II save layouts.
//! Port of `src/persistence/q2-containers.ts`: classic (`server.ssv`,
//! `level.sv2` metadata) and rerelease (`EVAS` server, sparse level
//! metadata) codecs, configstring packing, and area-portal bytes.

use crate::save_value::SaveFormatError;
use crate::source_bytes::{byte_text, read_fixed, text_bytes, write_fixed};

/// MAX_CONFIGSTRINGS * MAX_QPATH of Quake II 3.20.
pub const Q2_CLASSIC_CONFIGSTRINGS: usize = 2080;
/// Classic configstring width.
pub const Q2_CLASSIC_CONFIGSTRING_WIDTH: usize = 64;
/// MAX_CONFIGSTRINGS and the 96 byte slot of the API 2023 engine.
pub const Q2_RERELEASE_CONFIGSTRINGS: usize = 12448;
/// Rerelease configstring width.
pub const Q2_RERELEASE_CONFIGSTRING_WIDTH: usize = 96;
/// MAX_MAP_AREAPORTALS of Quake II 3.20; every entry is a 32 bit qboolean.
pub const Q2_CLASSIC_AREA_PORTALS: usize = 1024;

const EVAS: &[u8] = b"EVAS";
const MAX_FIELD: u32 = 65536;
const LEVEL_END: u32 = 0xffffffff;

/// One saved cvar pair.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedCvar {
    pub name: String,
    pub value: String,
}

/// Classic server save.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicServerSave {
    pub comment: String,
    pub map_command: String,
    pub cvars: Vec<SavedCvar>,
}

/// Rerelease server save: classic shape plus timestamp and kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseServerSave {
    pub comment: String,
    pub map_command: String,
    pub cvars: Vec<SavedCvar>,
    /// Unix seconds.
    pub timestamp: u64,
    /// 0 manual, 1 autosave, 2 the third kind the engine defines.
    pub kind: u8,
}

/// Level metadata: configstrings plus portal bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2LevelMetadata {
    pub configstrings: Vec<(usize, String)>,
    pub portal_bytes: Vec<u8>,
}

fn err(path: &str, message: &str) -> SaveFormatError {
    SaveFormatError {
        path: path.to_string(),
        message: message.to_string(),
    }
}

/// The engine keeps configstrings as one flat array of fixed slots. A
/// string longer than its slot continues through the following slots, so
/// the array, not the individual slot, is what a save file holds.
pub fn pack_configstrings(
    entries: &[(usize, String)],
    count: usize,
    width: usize,
) -> Result<Vec<u8>, SaveFormatError> {
    let mut memory = vec![0u8; count * width];
    let mut ordered: Vec<&(usize, String)> = entries.iter().collect();
    ordered.sort_by_key(|(index, _)| *index);
    for (index, value) in ordered {
        if *index >= count {
            return Err(err("q2.configstring", "configstring index outside the source range"));
        }
        if value.contains('\0') {
            return Err(err("q2.configstring", "configstring contains an interior NUL"));
        }
        let bytes = text_bytes(value).map_err(|_| err("q2.configstring", "configstring is not byte-valued"))?;
        let start = index * width;
        if start + bytes.len() >= memory.len() {
            return Err(err("q2.configstring", "configstring runs past the configstring array"));
        }
        let fill_end = (start + bytes.len().max(0).max(width) + 1).min(memory.len());
        memory[start..fill_end].fill(0);
        memory[start..start + bytes.len()].copy_from_slice(&bytes);
    }
    Ok(memory)
}

/// Inverse of `pack_configstrings`: a slot begins a string unless an
/// earlier string's text still covers it.
pub fn unpack_configstrings(memory: &[u8], count: usize, width: usize) -> Vec<(usize, String)> {
    let mut entries = Vec::new();
    let mut covered = 0;
    for index in 0..count {
        let start = index * width;
        if memory.get(start).copied().unwrap_or(0) == 0 || start < covered {
            continue;
        }
        let mut end = start;
        while end < memory.len() && memory[end] != 0 {
            end += 1;
        }
        entries.push((index, byte_text(&memory[start..end])));
        covered = end + 1;
    }
    entries
}

/// The `portalopen` array as the original writes it: 1024 little endian ints.
pub fn classic_portal_bytes(portals: &[(usize, bool)]) -> Result<Vec<u8>, SaveFormatError> {
    let mut bytes = vec![0u8; Q2_CLASSIC_AREA_PORTALS * 4];
    for (portal, open) in portals {
        if *portal >= Q2_CLASSIC_AREA_PORTALS {
            return Err(err("q2.portals", "area portal outside MAX_MAP_AREAPORTALS"));
        }
        let value: u32 = if *open { 1 } else { 0 };
        bytes[portal * 4..portal * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
    Ok(bytes)
}

/// Open portals of a classic `portalopen` array; a closed portal is the
/// default and is not listed.
pub fn classic_portals_from(bytes: &[u8]) -> Result<Vec<(usize, bool)>, SaveFormatError> {
    if bytes.len() != Q2_CLASSIC_AREA_PORTALS * 4 {
        return Err(err("q2.portals", "classic portal state must hold MAX_MAP_AREAPORTALS ints"));
    }
    let mut portals = Vec::new();
    for portal in 0..Q2_CLASSIC_AREA_PORTALS {
        let value = u32::from_le_bytes([
            bytes[portal * 4],
            bytes[portal * 4 + 1],
            bytes[portal * 4 + 2],
            bytes[portal * 4 + 3],
        ]);
        if value != 0 {
            portals.push((portal, true));
        }
    }
    Ok(portals)
}

/// One byte per portal of the map; the count must be the map's own, which
/// the engine compares on load.
pub fn rerelease_portal_bytes(
    portals: &[(usize, bool)],
    count: usize,
) -> Result<Vec<u8>, SaveFormatError> {
    if count > 0xffff {
        return Err(err("q2.portals", "invalid area portal count"));
    }
    let mut bytes = vec![0u8; count];
    for (portal, open) in portals {
        if *portal >= count {
            return Err(err("q2.portals", "area portal outside the map's portal count"));
        }
        bytes[*portal] = if *open { 1 } else { 0 };
    }
    Ok(bytes)
}

/// Open portals of a rerelease portal-byte array.
pub fn rerelease_portals_from(bytes: &[u8]) -> Vec<(usize, bool)> {
    bytes
        .iter()
        .enumerate()
        .filter(|(_, value)| **value != 0)
        .map(|(portal, _)| (portal, true))
        .collect()
}

fn read_length_string(reader: &mut ContainerReader) -> Result<String, SaveFormatError> {
    let length = reader.read_u32()?;
    if length > MAX_FIELD {
        return Err(err("q2-rerelease", "save string is implausibly long"));
    }
    Ok(byte_text(reader.read_bytes(length as usize)?))
}

fn write_length_string(out: &mut Vec<u8>, value: &str) -> Result<(), SaveFormatError> {
    let bytes = text_bytes(value).map_err(|_| err("q2-rerelease", "save string is not byte-valued"))?;
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&bytes);
    Ok(())
}

/// Decode a classic `server.ssv`.
pub fn decode_q2_classic_server(bytes: &[u8]) -> Result<Q2ClassicServerSave, SaveFormatError> {
    let mut reader = ContainerReader::new(bytes, "q2/server.ssv");
    let comment = reader.read_fixed(32);
    let map_command = reader.read_fixed(128);
    let mut cvars = Vec::new();
    while reader.remaining() > 0 {
        let name = reader.read_fixed(128);
        let value = reader.read_fixed(128);
        cvars.push(SavedCvar { name, value });
    }
    Ok(Q2ClassicServerSave {
        comment,
        map_command,
        cvars,
    })
}

/// Encode a classic `server.ssv`.
pub fn encode_q2_classic_server(save: &Q2ClassicServerSave) -> Result<Vec<u8>, SaveFormatError> {
    let map_err = |_| err("q2/server.ssv", "save field does not fit its slot");
    let mut out = write_fixed(&save.comment, 32).map_err(map_err)?;
    out.extend_from_slice(&write_fixed(&save.map_command, 128).map_err(map_err)?);
    for cvar in &save.cvars {
        out.extend_from_slice(&write_fixed(&cvar.name, 128).map_err(map_err)?);
        out.extend_from_slice(&write_fixed(&cvar.value, 128).map_err(map_err)?);
    }
    Ok(out)
}

/// Decode classic level metadata (`.sv2`): the configstring array then the
/// raw portal bytes.
pub fn decode_q2_classic_level_metadata(bytes: &[u8]) -> Result<Q2LevelMetadata, SaveFormatError> {
    let size = Q2_CLASSIC_CONFIGSTRINGS * Q2_CLASSIC_CONFIGSTRING_WIDTH;
    if bytes.len() < size {
        return Err(err("q2.sv2", "classic level metadata is shorter than the configstring array"));
    }
    Ok(Q2LevelMetadata {
        configstrings: unpack_configstrings(&bytes[..size], Q2_CLASSIC_CONFIGSTRINGS, Q2_CLASSIC_CONFIGSTRING_WIDTH),
        portal_bytes: bytes[size..].to_vec(),
    })
}

/// Encode classic level metadata.
pub fn encode_q2_classic_level_metadata(save: &Q2LevelMetadata) -> Result<Vec<u8>, SaveFormatError> {
    let mut out = pack_configstrings(&save.configstrings, Q2_CLASSIC_CONFIGSTRINGS, Q2_CLASSIC_CONFIGSTRING_WIDTH)?;
    out.extend_from_slice(&save.portal_bytes);
    Ok(out)
}

/// Decode a rerelease `server.ssv` (`EVAS` signature).
pub fn decode_q2_rerelease_server(bytes: &[u8]) -> Result<Q2RereleaseServerSave, SaveFormatError> {
    let mut reader = ContainerReader::new(bytes, "q2-rerelease/server.ssv");
    if reader.read_bytes(4)? != EVAS {
        return Err(err("q2-rerelease", "missing EVAS save signature"));
    }
    let kind = reader.read_u8()?;
    if kind > 2 {
        return Err(err("q2-rerelease", "unknown save type"));
    }
    let comment = read_length_string(&mut reader)?;
    let low = reader.read_u32()? as u64;
    let high = reader.read_u32()? as u64;
    let map_command = read_length_string(&mut reader)?;
    let mut cvars = Vec::new();
    while reader.remaining() > 0 {
        let name = read_length_string(&mut reader)?;
        if name.is_empty() {
            break;
        }
        cvars.push(SavedCvar {
            name,
            value: read_length_string(&mut reader)?,
        });
    }
    if reader.remaining() != 0 {
        return Err(err("q2-rerelease", "trailing server metadata"));
    }
    Ok(Q2RereleaseServerSave {
        comment,
        map_command,
        cvars,
        timestamp: (high << 32) | low,
        kind,
    })
}

/// Encode a rerelease `server.ssv`.
pub fn encode_q2_rerelease_server(save: &Q2RereleaseServerSave) -> Result<Vec<u8>, SaveFormatError> {
    let mut out = EVAS.to_vec();
    out.push(save.kind);
    write_length_string(&mut out, &save.comment)?;
    out.extend_from_slice(&((save.timestamp & 0xffff_ffff) as u32).to_le_bytes());
    out.extend_from_slice(&((save.timestamp >> 32) as u32).to_le_bytes());
    write_length_string(&mut out, &save.map_command)?;
    for cvar in &save.cvars {
        if cvar.name.is_empty() {
            return Err(err("q2-rerelease", "a cvar needs a name"));
        }
        write_length_string(&mut out, &cvar.name)?;
        write_length_string(&mut out, &cvar.value)?;
    }
    Ok(out)
}

/// Decode rerelease level metadata: `index u32, length u8, text` per
/// non-empty slot, an index of -1, then the portal count (u16) and one
/// byte per portal.
pub fn decode_q2_rerelease_level_metadata(bytes: &[u8]) -> Result<Q2LevelMetadata, SaveFormatError> {
    let mut reader = ContainerReader::new(bytes, "q2-rerelease/level.sv2");
    let mut memory = vec![0u8; Q2_RERELEASE_CONFIGSTRINGS * Q2_RERELEASE_CONFIGSTRING_WIDTH];
    loop {
        let index = reader.read_u32()? as usize;
        if index == LEVEL_END as usize {
            break;
        }
        if index >= Q2_RERELEASE_CONFIGSTRINGS {
            return Err(err("q2-rerelease", "configstring outside source range"));
        }
        let length = reader.read_u8()? as usize;
        if length > Q2_RERELEASE_CONFIGSTRING_WIDTH {
            return Err(err("q2-rerelease", "configstring longer than its slot"));
        }
        let start = index * Q2_RERELEASE_CONFIGSTRING_WIDTH;
        memory[start..start + length].copy_from_slice(reader.read_bytes(length)?);
    }
    let portal_count = reader.read_u16()? as usize;
    let portal_bytes = reader.read_bytes(portal_count)?.to_vec();
    if reader.remaining() != 0 {
        return Err(err("q2-rerelease", "trailing level metadata"));
    }
    Ok(Q2LevelMetadata {
        configstrings: unpack_configstrings(&memory, Q2_RERELEASE_CONFIGSTRINGS, Q2_RERELEASE_CONFIGSTRING_WIDTH),
        portal_bytes,
    })
}

/// Encode rerelease level metadata.
pub fn encode_q2_rerelease_level_metadata(save: &Q2LevelMetadata) -> Result<Vec<u8>, SaveFormatError> {
    let memory = pack_configstrings(&save.configstrings, Q2_RERELEASE_CONFIGSTRINGS, Q2_RERELEASE_CONFIGSTRING_WIDTH)?;
    let width = Q2_RERELEASE_CONFIGSTRING_WIDTH;
    let mut slots: Vec<(usize, usize)> = Vec::new();
    for index in 0..Q2_RERELEASE_CONFIGSTRINGS {
        let start = index * width;
        if memory[start] == 0 {
            continue;
        }
        let mut end = start;
        while end < memory.len() && memory[end] != 0 {
            end += 1;
        }
        slots.push((index, (end - start).min(width)));
    }
    if save.portal_bytes.len() > 0xffff {
        return Err(err("q2-rerelease", "too many area portals"));
    }
    let mut out = Vec::new();
    for (index, length) in slots {
        out.extend_from_slice(&(index as u32).to_le_bytes());
        out.push(length as u8);
        let start = index * width;
        out.extend_from_slice(&memory[start..start + length]);
    }
    out.extend_from_slice(&LEVEL_END.to_le_bytes());
    out.extend_from_slice(&(save.portal_bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(&save.portal_bytes);
    Ok(out)
}

struct ContainerReader<'a> {
    bytes: &'a [u8],
    offset: usize,
    context: &'a str,
}

impl<'a> ContainerReader<'a> {
    fn new(bytes: &'a [u8], context: &'a str) -> Self {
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
            return Err(err(self.context, "truncated save metadata"));
        }
        let slice = &self.bytes[self.offset..self.offset + length];
        self.offset += length;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, SaveFormatError> {
        Ok(self.read_bytes(1)?[0])
    }

    fn read_u16(&mut self) -> Result<u16, SaveFormatError> {
        let bytes = self.read_bytes(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn read_u32(&mut self) -> Result<u32, SaveFormatError> {
        let bytes = self.read_bytes(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn read_fixed(&mut self, width: usize) -> String {
        let remaining = self.remaining();
        let take = width.min(remaining);
        // Zero-pad short tails so read_fixed sees the NUL terminator.
        let mut padded = self.bytes[self.offset..self.offset + take].to_vec();
        padded.extend(std::iter::repeat(0).take(width - take));
        self.offset += take;
        read_fixed(&padded, width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configstrings_round_trip() {
        let entries = vec![
            (0usize, "base1".to_string()),
            (13, "hello".to_string()),
            (14, "world".to_string()),
        ];
        let memory = pack_configstrings(&entries, 2080, 64).unwrap();
        let back = unpack_configstrings(&memory, 2080, 64);
        assert_eq!(back, entries);
        // A string spanning slots covers the following slot starts.
        let long = "x".repeat(70);
        let memory = pack_configstrings(&[(0, long.clone())], 4, 64).unwrap();
        let back = unpack_configstrings(&memory, 4, 64);
        assert_eq!(back, vec![(0, long)]);
        assert!(pack_configstrings(&[(2080, "nope".to_string())], 2080, 64).is_err());
        assert!(pack_configstrings(&[(0, "a\0b".to_string())], 2080, 64).is_err());
    }

    #[test]
    fn portals_round_trip() {
        let bytes = classic_portal_bytes(&[(0, true), (1023, true)]).unwrap();
        assert_eq!(classic_portals_from(&bytes).unwrap(), vec![(0, true), (1023, true)]);
        assert!(classic_portals_from(&[0u8; 10]).is_err());
        let bytes = rerelease_portal_bytes(&[(1, true)], 3).unwrap();
        assert_eq!(rerelease_portals_from(&bytes), vec![(1, true)]);
        assert!(rerelease_portal_bytes(&[(3, true)], 3).is_err());
    }

    #[test]
    fn classic_server_round_trip() {
        let save = Q2ClassicServerSave {
            comment: "evening".to_string(),
            map_command: "base1".to_string(),
            cvars: vec![SavedCvar {
                name: "skill".to_string(),
                value: "2".to_string(),
            }],
        };
        let bytes = encode_q2_classic_server(&save).unwrap();
        assert_eq!(decode_q2_classic_server(&bytes).unwrap(), save);
    }

    #[test]
    fn classic_level_round_trip() {
        let meta = Q2LevelMetadata {
            configstrings: vec![(0, "base1".to_string())],
            portal_bytes: classic_portal_bytes(&[(5, true)]).unwrap(),
        };
        let bytes = encode_q2_classic_level_metadata(&meta).unwrap();
        assert_eq!(decode_q2_classic_level_metadata(&bytes).unwrap(), meta);
        assert!(decode_q2_classic_level_metadata(&[0u8; 10]).is_err());
    }

    #[test]
    fn rerelease_server_round_trip() {
        let save = Q2RereleaseServerSave {
            comment: "evening".to_string(),
            map_command: "base1$start".to_string(),
            cvars: vec![SavedCvar {
                name: "skill".to_string(),
                value: "2".to_string(),
            }],
            timestamp: 1_700_000_000,
            kind: 1,
        };
        let bytes = encode_q2_rerelease_server(&save).unwrap();
        assert!(bytes.starts_with(b"EVAS"));
        assert_eq!(decode_q2_rerelease_server(&bytes).unwrap(), save);
        assert!(decode_q2_rerelease_server(b"nope").is_err());
    }

    #[test]
    fn rerelease_level_round_trip() {
        let meta = Q2LevelMetadata {
            configstrings: vec![(0, "base1".to_string()), (100, "q2".to_string())],
            portal_bytes: vec![1, 0, 1],
        };
        let bytes = encode_q2_rerelease_level_metadata(&meta).unwrap();
        assert_eq!(decode_q2_rerelease_level_metadata(&bytes).unwrap(), meta);
    }
}

