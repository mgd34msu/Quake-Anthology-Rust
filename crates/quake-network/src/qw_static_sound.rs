// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld static sounds and downloads.
//! Port of the static-sound and download arms in
//! `src/network/q1/quakeworld.ts` for both profiles
//! (byte/short sound index), plus the download result
//! decode.

use crate::coord::MessageReader;

/// Decoded static sound.
#[derive(Clone, Debug, PartialEq)]
pub struct StaticSound {
    pub index: i32,
    pub origin: [f64; 3],
    pub volume: i32,
    pub attenuation: f64,
}

/// `decode` static-sound arm.
pub fn read_quake_world_static_sound(
    reader: &mut MessageReader<'_>,
    wide: bool,
    flags: i32,
) -> StaticSound {
    let origin = [
        crate::prfl::read_coord_flags(reader, flags),
        crate::prfl::read_coord_flags(reader, flags),
        crate::prfl::read_coord_flags(reader, flags),
    ];
    let index = if wide {
        reader.short() as u32 as i32 & 0xffff
    } else {
        reader.byte() as i32
    };
    StaticSound {
        index,
        origin,
        volume: reader.byte() as i32,
        attenuation: reader.byte() as f64 / 64.0,
    }
}

/// Decoded download result.
#[derive(Clone, Debug, PartialEq)]
pub enum QwDownload {
    Missing,
    Data { percent: i32, bytes: Vec<u8> },
}

/// `decode` download arm.
pub fn read_quake_world_download(reader: &mut MessageReader<'_>) -> Result<QwDownload, String> {
    let size = reader.short();
    let percent = reader.byte() as i32;
    if size == -1 {
        return Ok(QwDownload::Missing);
    }
    if size < 0 {
        return Err("Invalid download size".to_string());
    }
    let mut bytes = vec![0u8; size as usize];
    for byte in &mut bytes {
        *byte = reader.byte();
    }
    if reader.badread {
        return Err("Truncated message".to_string());
    }
    Ok(QwDownload::Data { percent, bytes })
}

#[cfg(test)]
mod qw_static_sound_tests {
    use super::*;

    #[test]
    fn downloads() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&(-1i16).to_le_bytes());
        bytes.push(0);
        let mut reader = MessageReader::new(&bytes);
        assert_eq!(read_quake_world_download(&mut reader).unwrap(), QwDownload::Missing);
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&3i16.to_le_bytes());
        bytes.push(50);
        bytes.extend_from_slice(b"abc");
        let mut reader = MessageReader::new(&bytes);
        match read_quake_world_download(&mut reader).unwrap() {
            QwDownload::Data { percent, bytes } => {
                assert_eq!(percent, 50);
                assert_eq!(bytes, b"abc");
            }
            other => panic!("wrong: {other:?}"),
        }
    }

    #[test]
    fn static_sounds() {
        let mut bytes = Vec::new();
        for value in [8i16, 16, 24] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.push(9);
        bytes.push(255);
        bytes.push(64);
        let mut reader = MessageReader::new(&bytes);
        let sound = read_quake_world_static_sound(&mut reader, false, 0);
        assert_eq!(sound.index, 9);
        assert_eq!(sound.origin, [1.0, 2.0, 3.0]);
        assert_eq!(sound.attenuation, 1.0);
    }
}
