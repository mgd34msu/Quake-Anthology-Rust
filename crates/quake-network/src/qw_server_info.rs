// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld server info/download writers.
//! Port of `writeQuakeWorldServerData` and
//! `writeQuakeWorldDownload` in `src/network/q1/quakeworld.ts`.

use crate::coord::SizeBuf;

/// Move variables (server-data suffix).
#[derive(Clone, Debug, PartialEq)]
pub struct QwMoveVariables {
    pub gravity: f64,
    pub stop_speed: f64,
    pub max_speed: f64,
    pub spectator_max_speed: f64,
    pub accelerate: f64,
    pub air_accelerate: f64,
    pub water_accelerate: f64,
    pub friction: f64,
    pub water_friction: f64,
    pub entity_gravity: f64,
}

/// `writeQuakeWorldServerData`.
pub fn write_quake_world_server_data(
    buf: &mut SizeBuf,
    server_count: i32,
    game_directory: &str,
    player_slot: i32,
    spectator: bool,
    level: &str,
    variables: &QwMoveVariables,
) {
    buf.write_byte(11);
    buf.write_long(28);
    buf.write_long(server_count);
    buf.write_string(Some(game_directory));
    buf.write_byte((player_slot | if spectator { 128 } else { 0 }) as u8);
    buf.write_string(Some(level));
    for value in [
        variables.gravity,
        variables.stop_speed,
        variables.max_speed,
        variables.spectator_max_speed,
        variables.accelerate,
        variables.air_accelerate,
        variables.water_accelerate,
        variables.friction,
        variables.water_friction,
        variables.entity_gravity,
    ] {
        buf.write_float(value as f32);
    }
}

/// Download result.
#[derive(Clone, Debug, PartialEq)]
pub enum QwDownload {
    Missing,
    Block { percent: i32, bytes: Vec<u8> },
}

/// `writeQuakeWorldDownload`.
pub fn write_quake_world_download(buf: &mut SizeBuf, result: &QwDownload) -> Result<(), String> {
    buf.write_byte(41);
    match result {
        QwDownload::Missing => {
            buf.write_short(-1);
            buf.write_byte(0);
        }
        QwDownload::Block { percent, bytes } => {
            if bytes.len() > 768 {
                return Err("QuakeWorld download block exceeds source block size".to_string());
            }
            buf.write_short(bytes.len() as i16);
            buf.write_byte(*percent as u8);
            for byte in bytes {
                buf.write_byte(*byte);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod qw_server_info_tests {
    use super::*;

    #[test]
    fn server_data() {
        let variables = QwMoveVariables {
            gravity: 800.0,
            stop_speed: 100.0,
            max_speed: 320.0,
            spectator_max_speed: 640.0,
            accelerate: 10.0,
            air_accelerate: 1.0,
            water_accelerate: 4.0,
            friction: 6.0,
            water_friction: 4.0,
            entity_gravity: 1.0,
        };
        let mut buf = SizeBuf::new(256);
        write_quake_world_server_data(&mut buf, 100, "id1", 3, true, "q1dm1", &variables);
        assert_eq!(buf.data[0], 11);
        assert_eq!(i32::from_le_bytes(buf.data[1..5].try_into().unwrap()), 28);
        assert_eq!(i32::from_le_bytes(buf.data[5..9].try_into().unwrap()), 100);
        // player slot with spectator bit
        assert_eq!(buf.data[13], 0x83);
        // 10 trailing floats
        let floats = &buf.data[buf.offset - 40..];
        assert_eq!(f32::from_le_bytes(floats[0..4].try_into().unwrap()), 800.0);
    }

    #[test]
    fn downloads() {
        let mut buf = SizeBuf::new(1024);
        write_quake_world_download(&mut buf, &QwDownload::Missing).unwrap();
        assert_eq!(&buf.data[..buf.offset], &[41, 255, 255, 0]);
        let mut buf = SizeBuf::new(1024);
        write_quake_world_download(
            &mut buf,
            &QwDownload::Block {
                percent: 50,
                bytes: b"abc".to_vec(),
            },
        )
        .unwrap();
        assert_eq!(&buf.data[..buf.offset], &[41, 3, 0, 50, b'a', b'b', b'c']);
        assert!(write_quake_world_download(
            &mut SizeBuf::new(1024),
            &QwDownload::Block {
                percent: 1,
                bytes: vec![0u8; 769],
            }
        )
        .is_err());
    }
}
