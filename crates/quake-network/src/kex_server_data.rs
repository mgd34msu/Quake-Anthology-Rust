// SPDX-License-Identifier: GPL-2.0-or-later
//! KEX serverdata parse.
//! Pure core of the rerelease serverdata reader in
//! `createKexContext` in
//! `src/network/q2/codecs/kexdemo.ts`: server count,
//! attract loop, server fps, gamedir, split-client list,
//! and level name.

use crate::coord::MessageReader;

/// Parsed server-data.
#[derive(Clone, Debug, PartialEq)]
pub struct KexServerData {
    pub server_count: i64,
    pub attract_loop: bool,
    pub server_fps: i64,
    pub game_directory: String,
    pub client_number: i64,
    pub client_numbers: Vec<i64>,
    pub level_name: String,
}

/// `readServerData` (rerelease flavor).
pub fn read_kex_server_data(reader: &mut MessageReader<'_>) -> Result<KexServerData, String> {
    let server_count = reader.long() as i64;
    let attract_loop = reader.byte() != 0;
    let server_fps = reader.byte() as i64;
    let game_directory = reader.string(2047);
    let client_number_initial = reader.short() as i64;
    let mut client_numbers = Vec::new();
    let client_number = if client_number_initial == -2 {
        let count = reader.short() as i64;
        if !(1..=8).contains(&count) {
            return Err("Invalid KEX split count".to_string());
        }
        for _ in 0..count {
            client_numbers.push(reader.short() as i64);
        }
        client_numbers.first().copied().unwrap_or(-1)
    } else {
        client_numbers.push(client_number_initial);
        client_number_initial
    };
    let level_name = reader.string(2047);
    Ok(KexServerData {
        server_count,
        attract_loop,
        server_fps,
        game_directory,
        client_number,
        client_numbers,
        level_name,
    })
}

/// `writeServerData` (rerelease flavor, inverse).
pub fn write_kex_server_data(buf: &mut crate::coord::SizeBuf, data: &KexServerData) {
    buf.write_long(data.server_count as i32);
    buf.write_byte(if data.attract_loop { 1 } else { 0 });
    buf.write_byte(data.server_fps as u8);
    buf.write_string(Some(&data.game_directory));
    if data.client_numbers.len() > 1 {
        buf.write_short(-2);
        buf.write_short(data.client_numbers.len() as i16);
        for number in &data.client_numbers {
            buf.write_short(*number as i16);
        }
    } else {
        buf.write_short(data.client_number as i16);
    }
    buf.write_string(Some(&data.level_name));
}

#[cfg(test)]
mod kex_server_data_tests {
    use super::*;

    fn data() -> KexServerData {
        KexServerData {
            server_count: 1234,
            attract_loop: true,
            server_fps: 60,
            game_directory: "base".to_string(),
            client_number: 0,
            client_numbers: vec![0],
            level_name: "q2dm1".to_string(),
        }
    }

    #[test]
    fn roundtrip() {
        let data = data();
        let mut buf = crate::coord::SizeBuf::new(256);
        write_kex_server_data(&mut buf, &data);
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        let back = read_kex_server_data(&mut reader).unwrap();
        assert_eq!(back, data);
        let mut split = data.clone();
        split.client_number = 2;
        split.client_numbers = vec![2, 5, 9];
        let mut buf = crate::coord::SizeBuf::new(256);
        write_kex_server_data(&mut buf, &split);
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        let back = read_kex_server_data(&mut reader).unwrap();
        assert_eq!(back.client_numbers, vec![2, 5, 9]);
        assert_eq!(back.client_number, 2);
    }

    #[test]
    fn bad_split_count() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&1i32.to_le_bytes());
        bytes.push(0);
        bytes.push(60);
        bytes.extend_from_slice(b"base\0");
        bytes.extend_from_slice(&(-2i16).to_le_bytes());
        bytes.extend_from_slice(&99i16.to_le_bytes());
        let mut reader = MessageReader::new(&bytes);
        assert!(read_kex_server_data(&mut reader).is_err());
    }
}
