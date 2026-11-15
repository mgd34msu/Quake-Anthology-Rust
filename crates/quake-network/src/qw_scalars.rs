// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld scalar message writers.
//! Pure core of the scalar arms of
//! `writeQuakeWorldMessage` in `src/network/q1/quakeworld.ts`:
//! stat, set-view, print, stufftext, light-style, frags,
//! stop-sound, pause, center-print, killed/found, finale,
//! cd-track, sell-screen, kick, ping, enter-time,
//! muzzle-flash, userinfo, choke-count, max-speed,
//! entity-gravity, set-info, server-info, packet-loss,
//! and nails.

use crate::coord::SizeBuf;

/// `writeQuakeWorldMessage` scalar arms.
#[derive(Clone, Debug, PartialEq)]
pub enum QwScalarMessage {
    Nop,
    Disconnect,
    Stat { index: i32, value: i32 },
    SetView { entity: i32 },
    Print { level: i32, text: String },
    Stufftext(String),
    SetAngle([f64; 3]),
    LightStyle { index: i32, value: String },
    Frags { slot: i32, value: i32 },
    StopSound { entity: i32, channel: i32 },
    Pause(bool),
    CenterPrint(String),
    KilledMonster,
    FoundSecret,
    Finale(String),
    CdTrack(i32),
    SellScreen,
    Kick(i32),
    Ping { slot: i32, value: i32 },
    EnterTime { slot: i32, value: f64 },
    MuzzleFlash { entity: i32 },
    Userinfo { slot: i32, user_id: i32, value: String },
    ChokeCount(i32),
    MaxSpeed(f64),
    EntityGravity(f64),
    SetInfo { slot: i32, key: String, value: String },
    ServerInfo { key: String, value: String },
    PacketLoss { slot: i32, value: i32 },
    Nails(Vec<[f64; 5]>),
}

/// `writeQuakeWorldMessage` (scalar arms).
pub fn write_quake_world_scalar(
    buf: &mut SizeBuf,
    message: &QwScalarMessage,
    flags: u32,
) -> Result<(), String> {
    match message {
        QwScalarMessage::Nop => buf.write_byte(1),
        QwScalarMessage::Disconnect => buf.write_byte(2),
        QwScalarMessage::Stat { index, value } => {
            buf.write_byte(if (0..=255).contains(value) { 3 } else { 38 });
            buf.write_byte(*index as u8);
            if (0..=255).contains(value) {
                buf.write_byte(*value as u8);
            } else {
                buf.write_long(*value);
            }
        }
        QwScalarMessage::SetView { entity } => {
            buf.write_byte(5);
            buf.write_short(*entity as i16);
        }
        QwScalarMessage::Print { level, text } => {
            buf.write_byte(8);
            buf.write_byte(*level as u8);
            buf.write_string(Some(text));
        }
        QwScalarMessage::Stufftext(text) => {
            buf.write_byte(9);
            buf.write_string(Some(text));
        }
        QwScalarMessage::SetAngle(angles) => {
            buf.write_byte(10);
            for angle in angles {
                buf.write_angle(*angle as f32);
            }
        }
        QwScalarMessage::LightStyle { index, value } => {
            buf.write_byte(12);
            buf.write_byte(*index as u8);
            buf.write_string(Some(value));
        }
        QwScalarMessage::Frags { slot, value } => {
            buf.write_byte(14);
            buf.write_byte(*slot as u8);
            buf.write_short(*value as i16);
        }
        QwScalarMessage::StopSound { entity, channel } => {
            buf.write_byte(16);
            buf.write_short((entity * 8 + channel) as i16);
        }
        QwScalarMessage::Pause(paused) => {
            buf.write_byte(24);
            buf.write_byte(if *paused { 1 } else { 0 });
        }
        QwScalarMessage::CenterPrint(text) => {
            buf.write_byte(26);
            buf.write_string(Some(text));
        }
        QwScalarMessage::KilledMonster => buf.write_byte(27),
        QwScalarMessage::FoundSecret => buf.write_byte(28),
        QwScalarMessage::Finale(text) => {
            buf.write_byte(31);
            buf.write_string(Some(text));
        }
        QwScalarMessage::CdTrack(track) => {
            buf.write_byte(32);
            buf.write_byte(*track as u8);
        }
        QwScalarMessage::SellScreen => buf.write_byte(33),
        QwScalarMessage::Kick(degrees) => {
            if *degrees != -2 && *degrees != -4 {
                return Err("QuakeWorld kick must be -2 or -4".to_string());
            }
            buf.write_byte(if *degrees == -2 { 34 } else { 35 });
        }
        QwScalarMessage::Ping { slot, value } => {
            buf.write_byte(36);
            buf.write_byte(*slot as u8);
            buf.write_short(*value as i16);
        }
        QwScalarMessage::EnterTime { slot, value } => {
            buf.write_byte(37);
            buf.write_byte(*slot as u8);
            buf.write_float(*value as f32);
        }
        QwScalarMessage::MuzzleFlash { entity } => {
            buf.write_byte(39);
            buf.write_short(*entity as i16);
        }
        QwScalarMessage::Userinfo {
            slot,
            user_id,
            value,
        } => {
            buf.write_byte(40);
            buf.write_byte(*slot as u8);
            buf.write_long(*user_id);
            buf.write_string(Some(value));
        }
        QwScalarMessage::ChokeCount(count) => {
            buf.write_byte(44);
            buf.write_byte(*count as u8);
        }
        QwScalarMessage::MaxSpeed(value) => {
            buf.write_byte(49);
            buf.write_float(*value as f32);
        }
        QwScalarMessage::EntityGravity(value) => {
            buf.write_byte(50);
            buf.write_float(*value as f32);
        }
        QwScalarMessage::SetInfo { slot, key, value } => {
            buf.write_byte(51);
            buf.write_byte(*slot as u8);
            buf.write_string(Some(key));
            buf.write_string(Some(value));
        }
        QwScalarMessage::ServerInfo { key, value } => {
            buf.write_byte(52);
            buf.write_string(Some(key));
            buf.write_string(Some(value));
        }
        QwScalarMessage::PacketLoss { slot, value } => {
            buf.write_byte(53);
            buf.write_byte(*slot as u8);
            buf.write_byte(*value as u8);
        }
        QwScalarMessage::Nails(projectiles) => {
            if projectiles.len() > 255 {
                return Err("Too many nail projectiles".to_string());
            }
            buf.write_byte(43);
            buf.write_byte(projectiles.len() as u8);
            for projectile in projectiles {
                let x = ((projectile[0] + 4096.0) / 2.0).trunc() as i64 & 0xfff;
                let y = ((projectile[1] + 4096.0) / 2.0).trunc() as i64 & 0xfff;
                let z = ((projectile[2] + 4096.0) / 2.0).trunc() as i64 & 0xfff;
                let pitch = ((projectile[3] * 16.0 / 360.0).trunc() as i64 & 15) as i64;
                let yaw = (projectile[4] * 256.0 / 360.0).trunc() as i64 & 0xff;
                for byte in [
                    x & 0xff,
                    ((x >> 8) & 15) | ((y & 15) << 4),
                    (y >> 4) & 0xff,
                    z & 0xff,
                    ((z >> 8) & 15) | (pitch << 4),
                    yaw & 0xff,
                ] {
                    buf.write_byte(byte as u8);
                }
            }
        }
    }
    let _ = flags;
    Ok(())
}

#[cfg(test)]
mod qw_scalars_tests {
    use super::*;

    fn bytes(message: &QwScalarMessage) -> Vec<u8> {
        let mut buf = SizeBuf::new(512);
        write_quake_world_scalar(&mut buf, message, 0).unwrap();
        buf.data[..buf.offset].to_vec()
    }

    #[test]
    fn small_messages() {
        assert_eq!(bytes(&QwScalarMessage::Nop), vec![1]);
        assert_eq!(bytes(&QwScalarMessage::Disconnect), vec![2]);
        assert_eq!(
            bytes(&QwScalarMessage::Stat { index: 1, value: 200 }),
            vec![3, 1, 200]
        );
        assert_eq!(
            bytes(&QwScalarMessage::Stat { index: 1, value: 70000 }),
            [38, 1, 0x70, 0x11, 0x01, 0x00]
        );
        assert_eq!(
            bytes(&QwScalarMessage::Print {
                level: 3,
                text: "hi".to_string()
            }),
            b"\x08\x03hi\0"
        );
        assert_eq!(bytes(&QwScalarMessage::Kick(-2)), vec![34]);
        assert!(write_quake_world_scalar(&mut SizeBuf::new(32), &QwScalarMessage::Kick(-3), 0).is_err());
        assert_eq!(
            bytes(&QwScalarMessage::PacketLoss { slot: 1, value: 5 }),
            vec![53, 1, 5]
        );
        assert_eq!(
            bytes(&QwScalarMessage::ServerInfo {
                key: "k".to_string(),
                value: "v".to_string()
            }),
            b"\x34k\0v\0"
        );
    }

    #[test]
    fn nails() {
        let out = bytes(&QwScalarMessage::Nails(vec![[0.0, 0.0, 0.0, 90.0, 180.0]]));
        assert_eq!(out.len(), 8);
        assert_eq!(out[0], 43);
    }
}
