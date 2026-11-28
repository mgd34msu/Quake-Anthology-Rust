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

/// `writeServerData` (rerelease flavor, inverse): body bytes only; the
/// `svc_serverdata` opcode and protocol long are the dispatch layer's
/// (mirroring `read_kex_server_data`, which reads no framing). Rejects a
/// split list over eight entries with `"Invalid KEX split player count"`
/// (`kex-write.ts`).
pub fn write_kex_server_data(
    buf: &mut crate::coord::SizeBuf,
    data: &KexServerData,
) -> Result<(), String> {
    buf.write_long(data.server_count as i32);
    buf.write_byte(if data.attract_loop { 1 } else { 0 });
    buf.write_byte(data.server_fps as u8);
    buf.write_string(Some(&data.game_directory));
    if data.client_numbers.len() > 1 {
        if data.client_numbers.len() > 8 {
            return Err("Invalid KEX split player count".to_string());
        }
        buf.write_short(-2);
        buf.write_short(data.client_numbers.len() as i16);
        for number in &data.client_numbers {
            buf.write_short(*number as i16);
        }
    } else {
        buf.write_short(data.client_number as i16);
    }
    buf.write_string(Some(&data.level_name));
    Ok(())
}
